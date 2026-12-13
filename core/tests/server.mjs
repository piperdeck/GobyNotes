// A real Stickler Server for core/tests/server_sync.rs: starts one on a temporary data folder (the server's test
// helpers), makes an account, prints `{"base", "username", "password"}` on one line, and stops when stdin closes.
import { startServer, user } from "../../apps/server/test/helpers.ts"

const t = await startServer()
const u = await user(t, "piper")
console.log(JSON.stringify({ base: t.base, username: u.username, password: u.password }))
process.stdin.resume()
process.stdin.on("end", async () => { await t.stop(); process.exit(0) })
