import { mkdtempSync, existsSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { DatabaseSync } from "node:sqlite"
import { test } from "node:test"
import assert from "node:assert/strict"
import { configFromEnv } from "../src/config.ts"
import { open } from "../src/db.ts"

test("STICKLER_* settings from before the rename still count, and GOBY_* wins", () => {
  assert.equal(configFromEnv({ STICKLER_SERVER_NAME: "Old" }).name, "Old")
  assert.equal(configFromEnv({ STICKLER_SERVER_NAME: "Old", GOBY_SERVER_NAME: "New" }).name, "New")
  assert.equal(configFromEnv({ STICKLER_DATA: "/old" }).dataDir, "/old")
})

test("stickler.db from before the rename is renamed to goby.db and opened", () => {
  const dir = mkdtempSync(join(tmpdir(), "goby-rename-"))
  try {
    const old = new DatabaseSync(join(dir, "stickler.db"))
    old.exec("CREATE TABLE marker (x); INSERT INTO marker VALUES (42);")
    old.close()
    open(dir).close()
    assert.ok(existsSync(join(dir, "goby.db")))
    assert.ok(!existsSync(join(dir, "stickler.db")))
    const check = new DatabaseSync(join(dir, "goby.db"))
    assert.equal((check.prepare("SELECT x FROM marker").get() as { x: number }).x, 42)
    check.close()
  } finally { rmSync(dir, { recursive: true, force: true }) }
})
