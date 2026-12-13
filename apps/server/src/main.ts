#!/usr/bin/env node
import { execFileSync } from "node:child_process"
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { configFromEnv, VERSION } from "./config.ts"
import { open } from "./db.ts"
import { note, noteFile } from "./mapping.ts"
import { loadDocument } from "./storage.ts"
import { Store } from "./store.ts"
import { Server } from "./server.ts"

const [command, ...args] = process.argv.slice(2)
const config = configFromEnv()

switch (command ?? "serve") {
  case "serve": {
    // A rejected promise deep in automerge-repo (a document that never finished arriving times out) must
    // not stop the server: the document is given up on, and the device asks for it again.
    process.on("unhandledRejection", (e) => console.error("Gave up on:", (e as Error)?.message ?? e))
    const server = new Server(config)
    await server.listen()
    for (const signal of ["SIGINT", "SIGTERM"] as const) {
      process.once(signal, async () => {
        await server.close()
        process.exit(0)
      })
    }
    break
  }

  case "backup": {
    // A consistent copy of the database while the server runs, and the images, in one tar file.
    const file = resolve(args[0] ?? usage())
    const tmp = mkdtempSync(join(tmpdir(), "stickler-backup-"))
    try {
      open(config.dataDir).prepare("VACUUM INTO ?").run(join(tmp, "stickler.db"))
      execFileSync("tar", ["-cf", file, "-C", tmp, "stickler.db", "-C", config.dataDir, "images"])
      console.log(`Backed up to ${file}. To restore, stop the server and unpack it into the data volume.`)
    } finally {
      rmSync(tmp, { recursive: true, force: true })
    }
    break
  }

  case "export": {
    // A user's notes as ordinary note files and images, readable by any Stickler without the server.
    const [username, folder] = args
    if (!username || !folder) usage()
    const store = new Store(open(config.dataDir))
    const user = store.userNamed(username)
    if (!user) {
      console.error(`There's no user named “${username}”.`)
      process.exit(1)
    }
    const notesDir = join(resolve(folder), "Notes")
    mkdirSync(join(notesDir, "Images"), { recursive: true })
    let count = 0, images = 0
    for (const m of store.notesOf(user.id)) {
      const shared = loadDocument(store.db, m.doc_id)
      if (!shared) continue
      const n = note(shared, loadDocument(store.db, m.personal_doc_id))
      writeFileSync(join(notesDir, `${m.note_id.toUpperCase()}.json`), noteFile(n))
      count++
      const files = [...((n.images as any[]) ?? []), ...((n.tables as any[]) ?? []).flatMap((t) => t.images ?? [])].map((i) => i?.file)
      for (const f of files) {
        const from = join(config.dataDir, "images", String(f))
        if (typeof f === "string" && /^[0-9a-f]{32}\.\w+$/.test(f) && existsSync(from) && !existsSync(join(notesDir, "Images", f))) {
          copyFileSync(from, join(notesDir, "Images", f))
          images++
        }
      }
    }
    console.log(`Exported ${count} notes and ${images} images for ${user.username} to ${notesDir}.`)
    break
  }

  case "version":
  case "--version":
    console.log(VERSION)
    break

  default:
    usage()
}

function usage(): never {
  console.error(`Stickler Server ${VERSION}

  stickler-server [serve]                  run the server
  stickler-server backup <file>            write a consistent snapshot (a tar of the database and images)
  stickler-server export <user> <folder>   write a user's notes as note files and images`)
  process.exit(2)
}
