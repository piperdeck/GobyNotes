#!/bin/zsh
# People editing one note at once through Stickler Server, in its container, with the Swift client (as the
# Mac would sync) and the JVM client (as Android would). Each scenario uploads objects.json's real shared
# document, shares it, has everyone edit at the same moment (START_AT), then checks with check.ts that
# every client's copy is the server's note, byte for byte, and what the scenario expects.
#
#   ./simulate.sh [two|five|offline|restart|drop|format|latency|all]     (default: all)
#
# Needs Docker, Xcode's Swift, Node 24.7+ and Android Studio's JDK. See README.md.
set -e
cd "${0:A:h}"
export JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
S=swift/.build/debug/spike; J=jvm/build/install/spike/bin/spike
NOTE=00000000-0000-4000-8000-000000000003  # objects.json's own id
DOC=../../format/fixtures/sync/objects.mac.shared.automerge
H=localhost:18080
NET=stickler-sim

(cd swift && swift build -q)
../../apps/android/gradlew -q -p jvm installDist
docker build -q -f ../../apps/server/Dockerfile -t stickler-server:dev ../.. >/dev/null
(cd ../../apps/server && npm install --silent --no-audit --no-fund)

json() { python3 -c "import sys,json;print(json.load(sys.stdin)$1)"; }
api() { curl -s -X "$1" "$H$2" -H "authorization: Bearer $3" -H 'content-type: application/json' ${4:+-d "$4"}; }

cleanup() {
  docker rm -f stickler-live stickler-toxi >/dev/null 2>&1 || true
  docker volume rm stickler-live-data >/dev/null 2>&1 || true
  docker network rm $NET >/dev/null 2>&1 || true
}

# A fresh server, its first account (piper, an admin), and the note uploaded and owned by piper.
start() {
  cleanup
  out=$(mktemp -d)
  docker network create $NET >/dev/null
  docker run -d --name stickler-live --network $NET -p 18080:8080 -v stickler-live-data:/data \
    -e STICKLER_ALLOW_HTTP=true -e STICKLER_ADVERTISE=false stickler-server:dev >/dev/null
  until curl -s $H/api/info >/dev/null; do sleep 0.3; done
  link=$(docker logs stickler-live 2>&1 | grep -o '/admin/setup/[A-Za-z0-9_-]*')
  curl -s -o /dev/null -c $out/cj -X POST "$H$link" --data-urlencode username=piper --data-urlencode displayName=Piper --data-urlencode password=piper-password
  typeset -gA TOKEN
  TOKEN[piper]=$(api POST /api/sessions "" '{"username":"piper","password":"piper-password","deviceName":"Piper Mac","platform":"macOS","protocol":1}' | json '["token"]')
  api POST /api/notes $TOKEN[piper] "{\"id\":\"$NOTE\"}" >/dev/null
  $S repo-import "ws://$H/api/ws?token=$TOKEN[piper]" $DOC $NOTE >/dev/null
  URL=automerge:$(api GET /api/notes $TOKEN[piper] | json '[0]["document"]')
  PIDS=(); COPIES=()
}

# person <name> <platform>: an account from an invite, signed in, with the note shared as an editor.
person() {
  local csrf code
  csrf=$(curl -s -b $out/cj $H/admin | grep -o 'name="csrf" value="[^"]*"' | head -1 | sed 's/.*value="//;s/"//')
  code=$(curl -s -b $out/cj -o /dev/null -w '%{redirect_url}' -X POST $H/admin/invites --data-urlencode csrf=$csrf | sed 's/.*invite=//')
  TOKEN[$1]=$(api POST /api/invites/$code/accept "" "{\"username\":\"$1\",\"displayName\":\"$1\",\"password\":\"$1-password\",\"deviceName\":\"$1's device\",\"platform\":\"$2\",\"protocol\":1}" | json '["token"]')
  api PUT /api/notes/$NOTE/shares $TOKEN[piper] "{\"username\":\"$1\",\"role\":\"editor\"}" >/dev/null
}

# client <S|J> <mode> <name> [host:port] [VAR=value…]: runs a client in the background, saving its copy.
client() {
  local bin=$S kind=$1 mode=$2 name=$3 host=${4:-$H}
  [ $kind = J ] && bin=$J
  shift 4 2>/dev/null || shift 3
  local ws="ws://$host/api/ws?token=$TOKEN[$name]"
  if [ $mode = repo-type ]; then
    env START_AT=$START_AT "$@" $bin repo-type $ws $URL $name $out/$name.automerge > $out/$name.log 2>&1 &
  else
    env START_AT=$START_AT "$@" $bin $mode $ws $URL $out/$name.automerge > $out/$name.log 2>&1 &
  fi
  PIDS+=($!); COPIES+=("$name=$out/$name.automerge")
}

# finish <scenario> <typists>: waits for everyone, then checks every copy against the server's.
finish() {
  local failed=0
  for p in $PIDS; do wait $p || failed=1; done
  for f in $out/*.log; do echo "-- ${${f:t}%.log}: $(grep -hE 'typed from|offline|back online|deleted|on [0-9]|FAIL' $f | tr '\n' ';' | sed 's/;$//')"; done
  docker exec stickler-live stickler-server export piper /tmp/export >/dev/null
  docker exec stickler-live cat /tmp/export/Notes/$NOTE.json > $out/server.json
  RUNS=$2 node --no-warnings check.ts $1 $out/server.json $COPIES || failed=1
  return $failed
}

later() { echo $(( $(date +%s) + $1 )); }

two() {
  start; person alex Android
  START_AT=$(later 6)
  client S repo-type piper; client J repo-type alex
  finish two piper,alex
}

five() {
  start; person alex Android; person sam Android; person kim macOS; person lee macOS
  START_AT=$(later 7)
  client S repo-type piper; client J repo-type alex; client J repo-type sam; client S repo-type kim; client S repo-type lee
  finish five piper,alex,sam,kim,lee
}

offline() {
  # alex and kim go offline for a couple of seconds while typing; kim also deletes "Bought on" offline,
  # just where piper (online) is typing.
  start; person alex Android; person kim macOS
  START_AT=$(later 6)
  # kim is offline from the start, so deletes "Bought on" without having seen any of piper's typing there.
  client S repo-type piper "" ANCHOR=Bought DELAY_MS=60 START_AT=$((START_AT + 1))
  client J repo-type alex "" OFFLINE=8-38 DELAY_MS=60
  client S repo-type kim "" ANCHOR=See OFFLINE=0-35 DELETE="Bought on" DELAY_MS=60
  finish offline piper,alex,kim
}

restart() {
  # The server restarts while three people type; they reconnect and catch up.
  start; person alex Android; person kim macOS
  START_AT=$(later 6)
  client S repo-type piper "" DELAY_MS=100 QUIET=8
  client J repo-type alex "" DELAY_MS=100 QUIET=8
  client S repo-type kim "" ANCHOR=See DELAY_MS=100 QUIET=8
  sleep $(( START_AT - $(date +%s) + 1 ))
  echo "-- restarting the server"; docker restart -t 5 stickler-live >/dev/null; echo "-- the server is back"
  finish restart piper,alex,kim
}

format() {
  # piper formats "Links and things" and "See … details" while alex types inside "Links", kim types
  # right after "things", and sam highlights "and things", deletes "for " and bolds the last line.
  start; person alex Android; person kim macOS; person sam Android
  START_AT=$(later 6)
  client S repo-format piper; client J repo-type alex "" ANCHOR=Lin; client S repo-type kim; client J repo-format sam
  finish format alex,kim
}

# Toxiproxy between clients and the server: proxy <port> <ms> <jitter ms> adds that much delay each way.
toxiproxy() {
  docker run -d --name stickler-toxi --network $NET -p 8474:8474 -p 18101-18103:18101-18103 ghcr.io/shopify/toxiproxy:2.9.0 >/dev/null
  until curl -s localhost:8474/version >/dev/null; do sleep 0.3; done
}
proxy() {
  curl -s -o /dev/null -X POST localhost:8474/proxies -d "{\"name\":\"p$1\",\"listen\":\"0.0.0.0:$1\",\"upstream\":\"stickler-live:8080\"}"
  for stream in upstream downstream; do
    curl -s -o /dev/null -X POST localhost:8474/proxies/p$1/toxics -d "{\"type\":\"latency\",\"stream\":\"$stream\",\"attributes\":{\"latency\":$2,\"jitter\":$3}}"
  done
}

drop() {
  # Everyone's connection drops for two seconds while they type, and the server stays up: as Wi-Fi does.
  start; person alex Android; person kim macOS
  toxiproxy; proxy 18101 20 10
  START_AT=$(later 6)
  client S repo-type piper localhost:18101 DELAY_MS=100 QUIET=8
  client J repo-type alex localhost:18101 DELAY_MS=100 QUIET=8
  client S repo-type kim localhost:18101 ANCHOR=See DELAY_MS=100 QUIET=8
  sleep $(( START_AT - $(date +%s) + 1 ))
  echo "-- cutting every connection"
  curl -s -o /dev/null -X POST localhost:8474/proxies/p18101 -d '{"enabled":false}'
  sleep 2
  curl -s -o /dev/null -X POST localhost:8474/proxies/p18101 -d '{"enabled":true}'
  echo "-- connections allowed again"
  finish drop piper,alex,kim
}

latency() {
  # Four people type at the same spot over links of different speeds (each way, with jitter), through
  # Toxiproxy; the slowest also deletes "and" from the same line.
  start; person alex Android; person kim macOS; person sam Android
  toxiproxy; proxy 18101 150 50; proxy 18102 400 150; proxy 18103 1000 300
  for port in 18101 18102 18103; do echo "-- a request through localhost:$port takes $(curl -s -o /dev/null -w '%{time_total}' localhost:$port/api/info)s"; done
  START_AT=$(later 8)
  client S repo-type piper "" QUIET=8
  client J repo-type alex localhost:18101 QUIET=8
  client S repo-type kim localhost:18102 QUIET=8
  client J repo-type sam localhost:18103 QUIET=8 DELETE=and DELETE_AT=15
  finish latency piper,alex,kim,sam
}

trap cleanup EXIT
failed=()
scenarios=($@)
[ ${#scenarios} -eq 0 -o "$1" = all ] && scenarios=(two five offline restart drop format latency)
for s in $scenarios; do
  echo "== $s"
  $s || failed+=($s)
done
[ ${#failed} -eq 0 ] && echo "== every scenario passed" || { echo "== failed: $failed"; exit 1; }
