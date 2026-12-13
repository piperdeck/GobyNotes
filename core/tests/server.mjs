// A real Stickler Server for core/tests/server_sync.rs: starts one on a temporary data folder (the server's test
// helpers), makes two accounts, prints `{"base", "username", "password", "other", "otherPassword"}` on one line, and
// stops when stdin closes.
import { startServer, user } from "../../apps/server/test/helpers.ts"

const t = await startServer()
const u = await user(t, "piper")
const o = await user(t, "sam")
console.log(JSON.stringify({ base: t.base, username: u.username, password: u.password, other: o.username, otherPassword: o.password }))
process.stdin.resume()
process.stdin.on("end", async () => { await t.stop(); process.exit(0) })
