import { Repo, type DocumentId, type PeerId } from "@automerge/automerge-repo"
import { WebSocketClientAdapter } from "@automerge/automerge-repo-network-websocket"
import { mkdtempSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { WebSocket } from "ws"
import { hashPassword } from "../src/auth.ts"
import { type Config, proxies } from "../src/config.ts"
import { Server } from "../src/server.ts"

/** A real server on a free port with its own data folder; `stop` removes both. */
export async function startServer(config: Partial<Config> = {}) {
  const dataDir = mkdtempSync(join(tmpdir(), "stickler-test-"))
  const server = new Server({
    dataDir, port: 0, name: "Test server", publicUrl: null, trustedProxies: proxies(""), allowHttp: true,
    maxImageBytes: 1024 * 1024, userQuotaBytes: null, advertise: false, ...config,
  })
  const log = console.log
  console.log = () => {}
  const port = await server.listen()
  console.log = log
  const base = `http://localhost:${port}`
  return {
    server, base, port,
    async stop() {
      await server.close()
      rmSync(dataDir, { recursive: true, force: true })
    },
  }
}

export type T = Awaited<ReturnType<typeof startServer>>

export async function call(t: T, method: string, path: string, token?: string | null, body?: unknown, headers: Record<string, string> = {}) {
  const res = await fetch(t.base + path, {
    method,
    headers: { ...(token ? { authorization: `Bearer ${token}` } : {}), ...(body !== undefined && !(body instanceof Uint8Array) ? { "content-type": "application/json" } : {}), ...headers },
    body: body === undefined ? undefined : body instanceof Uint8Array ? (body as any) : JSON.stringify(body),
  })
  const text = await res.text()
  let json: any = null
  try {
    json = text ? JSON.parse(text) : null
  } catch {}
  return { status: res.status, json, text, headers: res.headers }
}

const hashes = new Map<string, Promise<string>>()

/** Makes a user straight in the database and signs a device in for them. */
export async function user(t: T, username: string, extra: { admin?: boolean } = {}) {
  const password = `${username}-password`
  if (!hashes.has(password)) hashes.set(password, hashPassword(password))
  t.server.store.createUser({ username, displayName: username.toUpperCase(), passwordHash: await hashes.get(password)!, admin: extra.admin })
  return signIn(t, username, password)
}

export async function signIn(t: T, username: string, password = `${username}-password`, deviceName = `${username}'s Mac`) {
  const r = await call(t, "POST", "/api/sessions", null, { username, password, deviceName, platform: "macOS", appVersion: "0.6", protocol: 2 })
  if (r.status !== 201) throw new Error(`sign-in ${r.status} ${r.text}`)
  return { username, password, token: r.json.token as string, device: r.json.device }
}

/** A device's automerge-repo, connected to `/api/ws` with its token. */
export async function client(t: T, token: string, peerId = `peer-${Math.random().toString(36).slice(2)}`) {
  const adapter = new WebSocketClientAdapter(`ws://localhost:${t.port}/api/ws?token=${encodeURIComponent(token)}`)
  const repo = new Repo({ network: [adapter], peerId: peerId as PeerId, shareConfig: { announce: async () => true, access: async () => true } })
  await repo.networkSubsystem.whenReady()
  return { repo, peerId, close: () => repo.shutdown() }
}

/** `/api/live`, collecting every message. */
export async function live(t: T, token: string) {
  const ws = new WebSocket(`ws://localhost:${t.port}/api/live`, { headers: { authorization: `Bearer ${token}` } })
  const messages: any[] = []
  ws.on("message", (d) => messages.push(JSON.parse(String(d))))
  await new Promise((resolve, reject) => {
    ws.once("open", resolve)
    ws.once("error", reject)
  })
  await until(() => messages.some((m) => m.type === "hello"))
  return { ws, messages, send: (m: object) => ws.send(JSON.stringify(m)), close: () => ws.close() }
}

/** Waits for a condition, up to `ms`. */
export async function until(check: () => unknown, ms = 5000, what = "condition") {
  const end = Date.now() + ms
  while (Date.now() < end) {
    if (await check()) return
    await new Promise((r) => setTimeout(r, 20))
  }
  throw new Error(`timed out waiting for ${what}`)
}

export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
export type { DocumentId }
