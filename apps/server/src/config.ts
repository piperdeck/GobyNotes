import { BlockList, isIP } from "node:net"
import { readFileSync } from "node:fs"

/** The server's settings, from environment variables ("Running it" in specs/apps/server.md). */
export type Config = {
  dataDir: string
  port: number
  name: string
  publicUrl: string | null
  trustedProxies: BlockList
  allowHttp: boolean
  maxImageBytes: number
  /** Each user's default quota, in bytes; null for none. */
  userQuotaBytes: number | null
  advertise: boolean
}

/** package.json's version, shown as the apps show theirs: 0.5.0 as 0.5 (specs/project.md, "Versions"). */
export const VERSION: string = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version.replace(/\.0$/, "")
/** The protocol versions this server speaks, oldest first (format/SyncFormat.md, "Protocol"). */
export const PROTOCOLS = [2]

export function configFromEnv(env: NodeJS.ProcessEnv = process.env): Config {
  // shortcut: STICKLER_* settings from before the rename still count (GOBY_* wins); drop once no deployment uses them.
  env = { ...Object.fromEntries(Object.entries(env).filter(([k]) => k.startsWith("STICKLER_")).map(([k, v]) => ["GOBY_" + k.slice(9), v])), ...env }
  const flag = (v: string | undefined, fallback: boolean) => (v === undefined || v === "" ? fallback : /^(1|true|yes)$/i.test(v))
  const quota = Number(env.GOBY_USER_QUOTA_GB)
  return {
    dataDir: env.GOBY_DATA ?? "/data",
    port: Number(env.PORT ?? 8080),
    name: env.GOBY_SERVER_NAME || "Goby Server",
    publicUrl: env.GOBY_PUBLIC_URL?.replace(/\/+$/, "") || null,
    trustedProxies: proxies(env.GOBY_TRUSTED_PROXIES ?? ""),
    allowHttp: flag(env.GOBY_ALLOW_HTTP, false),
    maxImageBytes: Number(env.GOBY_MAX_IMAGE_MB || 25) * 1024 * 1024,
    userQuotaBytes: quota > 0 ? quota * 1024 ** 3 : null,
    advertise: flag(env.GOBY_ADVERTISE, true),
  }
}

/** A comma-separated list of addresses and CIDR ranges (`172.16.0.0/12`, `::1`). */
export function proxies(list: string): BlockList {
  const out = new BlockList()
  for (const entry of list.split(",").map((s) => s.trim()).filter(Boolean)) {
    const [address, prefix] = entry.split("/")
    const type = isIP(address) === 6 ? "ipv6" : "ipv4"
    if (!isIP(address)) throw new Error(`GOBY_TRUSTED_PROXIES: "${entry}" isn't an address`)
    if (prefix) out.addSubnet(address, Number(prefix), type)
    else out.addAddress(address, type)
  }
  return out
}
