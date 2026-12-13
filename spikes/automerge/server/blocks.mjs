// Blocks probe (specs/long/2026-12-05-automerge-storage-spike.md): JS Automerge is the reference for block markers.
//   node blocks.mjs write <file>   a note with blocks made by splitBlock, saved; prints what a block is underneath
//   node blocks.mjs read <file>    loads a document (from any binding) and prints its text's spans
import * as A from "@automerge/automerge"
import { readFileSync, writeFileSync } from "node:fs"

const [cmd, file] = process.argv.slice(2)
if (cmd === "write") {
    let doc = A.from({ text: "" })
    doc = A.change(doc, d => {
        A.splice(d, ["text"], 0, 0, "Groceries\nmilk\nbread")
        A.splitBlock(d, ["text"], 0, { type: "heading", parents: [], attrs: { level: 1 } })
        A.splitBlock(d, ["text"], 11, { type: "bullet", parents: [], attrs: {} })
        A.splitBlock(d, ["text"], 16, { type: "checklist", parents: [], attrs: { checked: true } })
        A.mark(d, ["text"], { start: 1, end: 5, expand: "after" }, "bold", true)
    })
    writeFileSync(file, A.save(doc))
    console.log("text:", JSON.stringify(doc.text.toString()))
    console.log("spans:", JSON.stringify(A.spans(doc, ["text"])))
    console.log("block at 0 as a raw object:", JSON.stringify(A.block(doc, ["text"], 0)))
} else if (cmd === "read") {
    const doc = A.load(readFileSync(file))
    console.log("text:", JSON.stringify(doc.text.toString()))
    console.log("spans:", JSON.stringify(A.spans(doc, ["text"])))
}
