import { argon2, createHash, randomBytes, timingSafeEqual } from "node:crypto"
import { promisify } from "node:util"

const argon2Async = promisify(argon2)
// OWASP's suggested Argon2id settings: 19 MiB, 2 passes; fine on a Raspberry Pi 4.
const params = { memory: 19456, passes: 2, parallelism: 1, tagLength: 32 }

/** An Argon2id hash in the PHC string form. */
export async function hashPassword(password: string): Promise<string> {
  const nonce = randomBytes(16)
  const hash = await argon2Async("argon2id", { message: password, nonce, ...params })
  return `$argon2id$v=19$m=${params.memory},t=${params.passes},p=${params.parallelism}$${nonce.toString("base64url")}$${hash.toString("base64url")}`
}

export async function verifyPassword(password: string, stored: string): Promise<boolean> {
  const m = /^\$argon2id\$v=19\$m=(\d+),t=(\d+),p=(\d+)\$([\w-]+)\$([\w-]+)$/.exec(stored)
  if (!m) return false
  const want = Buffer.from(m[5], "base64url")
  const got = await argon2Async("argon2id", {
    message: password, nonce: Buffer.from(m[4], "base64url"),
    memory: Number(m[1]), passes: Number(m[2]), parallelism: Number(m[3]), tagLength: want.length,
  })
  return timingSafeEqual(got, want)
}

export const newToken = () => randomBytes(32).toString("base64url")
export const tokenHash = (token: string) => createHash("sha256").update(token).digest("hex")

/** A password Goby accepts: at least 10 characters. */
export const passwordProblem = (p: unknown) =>
  typeof p !== "string" || [...p].length < 10 ? "The password needs at least 10 characters." : null
export const usernameProblem = (u: unknown) =>
  typeof u !== "string" || !/^[A-Za-z0-9._-]{1,40}$/.test(u) ? "A username is letters, digits, “.”, “_” and “-”." : null

/**
 * Failed sign-ins, per username and per address. In memory: a restart forgets them, which only
 * gives an attacker a fresh window after something they can't cause.
 */
export class RateLimit {
  private failures = new Map<string, number[]>()
  private limit: number
  private windowMs: number
  constructor(limit: number, windowMs: number) {
    this.limit = limit
    this.windowMs = windowMs
  }

  /** Seconds to wait before trying again, or 0. */
  wait(key: string, at = Date.now()): number {
    const recent = (this.failures.get(key) ?? []).filter((t) => t > at - this.windowMs)
    this.failures.set(key, recent)
    return recent.length >= this.limit ? Math.ceil((recent[0] + this.windowMs - at) / 1000) : 0
  }

  fail(key: string, at = Date.now()) {
    this.failures.set(key, [...(this.failures.get(key) ?? []), at])
  }

  clear(key: string) {
    this.failures.delete(key)
  }
}
