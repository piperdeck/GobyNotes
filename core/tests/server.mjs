// A real Stickler Server for core/tests/server_sync.rs: starts one on a temporary data folder (the server's test
// helpers), makes two accounts and one with a temporary password, prints `{"base", "username", "password", "other",
// "otherPassword", "temp", "tempPassword"}` on one line, and stops when stdin closes.
import { hashPassword } from "../../apps/server/src/auth.ts"
import { startServer, user } from "../../apps/server/test/helpers.ts"

const t = await startServer()
const u = await user(t, "piper")
const o = await user(t, "sam")
const tempPassword = "temporary-password"
t.server.store.createUser({ username: "temp", displayName: "Temp", passwordHash: await hashPassword(tempPassword), mustChangePassword: true })
console.log(JSON.stringify({ base: t.base, username: u.username, password: u.password, other: o.username, otherPassword: o.password, temp: "temp", tempPassword }))
process.stdin.resume()
process.stdin.on("end", async () => { await t.stop(); process.exit(0) })
