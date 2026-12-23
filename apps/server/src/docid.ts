import { createHash, randomBytes } from "node:crypto"

const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

/** 16 bytes as a document ID: base58check, as automerge-repo wrote them, so IDs from before protocol 3 stay the same. */
export function documentId(bytes: Uint8Array): string {
  const sum = createHash("sha256").update(createHash("sha256").update(bytes).digest()).digest().subarray(0, 4)
  const all = Buffer.concat([bytes, sum])
  let n = BigInt("0x" + all.toString("hex"))
  let out = ""
  while (n > 0n) {
    out = ALPHABET[Number(n % 58n)] + out
    n /= 58n
  }
  for (const b of all) {
    if (b !== 0) break
    out = "1" + out
  }
  return out
}

/** A note's shared document ID: its UUID's 16 bytes. */
export const noteDocId = (uuid: string) => documentId(Buffer.from(uuid.replace(/-/g, ""), "hex"))
export const newDocId = () => documentId(randomBytes(16))
