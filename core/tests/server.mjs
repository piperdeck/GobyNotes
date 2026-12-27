// A real Goby Server for core/tests/server_sync.rs: starts one on a temporary data folder (the server's test
// helpers), makes two accounts and one with a temporary password, prints `{"base", "username", "password", "other",
// "otherPassword", "temp", "tempPassword"}` on one line, and stops when stdin closes.
// It can also be restored from a backup (below).
import { cpSync, mkdirSync, rmSync } from "node:fs"
import { join } from "node:path"
import { createInterface } from "node:readline"
import { Server } from "../../apps/server/src/server.ts"
import { hashPassword } from "../../apps/server/src/auth.ts"
import { startServer, user } from "../../apps/server/test/helpers.ts"

const t = await startServer()
const u = await user(t, "piper")
const o = await user(t, "sam")
const tempPassword = "temporary-password"
t.server.store.createUser({ username: "temp", displayName: "Temp", passwordHash: await hashPassword(tempPassword), mustChangePassword: true })
console.log(JSON.stringify({ base: t.base, username: u.username, password: u.password, other: o.username, otherPassword: o.password, temp: "temp", tempPassword }))
// "backup" keeps a copy of what the server has, and "restore" starts it again from that; each answers with a line.
let server = t.server
const { dataDir } = server.config
const copy = `${dataDir}-backup`
for await (const command of createInterface({ input: process.stdin })) {
  if (command === "backup") {
    mkdirSync(copy)
    server.db.prepare("VACUUM INTO ?").run(join(copy, "goby.db"))
    cpSync(join(dataDir, "images"), join(copy, "images"), { recursive: true })
  } else if (command === "restore") {
    await server.close()
    rmSync(dataDir, { recursive: true })
    cpSync(copy, dataDir, { recursive: true })
    server = new Server({ ...server.config, port: t.port })
    const log = console.log
    console.log = () => {}
    await server.listen()
    console.log = log
  }
  console.log("done")
}
await server.close()
for (const d of [dataDir, copy]) rmSync(d, { recursive: true, force: true })
process.exit(0)
