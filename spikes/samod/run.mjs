// Does samod sync with Stickler Server? Starts a real server (the server's test helpers), runs the Rust samod client
// as one device, and checks it from a second device on JavaScript's automerge-repo, both ways. Run: ./run.sh
import { spawn } from "node:child_process"
import { createInterface } from "node:readline"
import { call, client, signIn, startServer, user, until } from "../../apps/server/test/helpers.ts"
import { noteDocId } from "../../apps/server/src/store.ts"
import * as A from "../../apps/server/node_modules/@automerge/automerge/dist/mjs/entrypoints/fullfat_node.js"

const t = await startServer()
try {
  const mac = await user(t, "piper")
  const uuid = "6F1C2B8A-1D2E-4F3A-9B8C-7D6E5F4A3B2C"
  const posted = await call(t, "POST", "/api/notes", mac.token, { id: uuid })
  if (posted.status !== 201) throw new Error(`POST /api/notes: ${posted.status}`)

  const lines = []
  const rust = spawn("target/debug/samod-check", [`ws://localhost:${t.port}/api/ws?token=${encodeURIComponent(mac.token)}`, uuid], { stdio: ["ignore", "pipe", "inherit"] })
  createInterface({ input: rust.stdout }).on("line", (l) => { lines.push(l); console.log(`  samod: ${l}`) })
  const exited = new Promise((r) => rust.on("exit", r))
  await until(() => lines.includes("synced"), 15000, "samod to sync")

  const phone = await signIn(t, "piper", undefined, "piper's Pixel")
  const js = await client(t, phone.token)
  const handle = await js.repo.find(noteDocId(uuid))
  const doc = handle.doc()
  if (doc.text !== "hello from samod") throw new Error(`automerge-repo read ${JSON.stringify(doc.text)}`)
  const messages = A.getHistory(doc).map((s) => s.change.message)
  if (!messages.includes('{"user":"piper","device":"samod"}')) throw new Error(`commit messages: ${JSON.stringify(messages)}`)
  console.log("  automerge-repo read samod's document, with who made it")
  handle.change((d) => { d.text = "hello from automerge-repo" })
  await until(() => lines.includes("saw hello from automerge-repo"), 15000, "samod to see the change")
  if ((await exited) !== 0) throw new Error("samod-check failed")
  js.close()
  console.log("✓ samod syncs with Stickler Server both ways")
} finally {
  await t.stop?.()
}
process.exit(0)
