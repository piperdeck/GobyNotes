import * as A from "@automerge/automerge"
import { mkdtempSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { WebSocket } from "ws"
import { hashPassword } from "../src/auth.ts"
import { type Config, proxies } from "../src/config.ts"
import { Server } from "../src/server.ts"
import { core } from "../src/core.ts"

/** A real server on a free port with its own data folder; `stop` removes both. */
export async function startServer(config: Partial<Config> = {}) {
  const dataDir = mkdtempSync(join(tmpdir(), "goby-test-"))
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
  const r = await call(t, "POST", "/api/sessions", null, { username, password, deviceName, platform: "macOS", appVersion: "0.6", protocol: 3 })
  if (r.status !== 201) throw new Error(`sign-in ${r.status} ${r.text}`)
  return { username, password, token: r.json.token as string, device: r.json.device }
}

/** One document at a scripted device, kept in step with the server's through its client. */
export class Handle<D = any> {
  readonly docId: string
  private client: Client
  constructor(client: Client, docId: string) {
    this.client = client
    this.docId = docId
  }
  doc(): D { return this.client.docs.get(this.docId) as D }
  change(fn: (d: any) => void) {
    this.client.docs.set(this.docId, A.change(this.client.docs.get(this.docId)!, fn))
    this.client.send(this.docId)
  }
  doneLoading() {}
}

/**
 * A scripted device speaking protocol 3 on `/api/ws` with its token: JavaScript Automerge's sync states, and the
 * core's messages. Like the apps, it starts every document again on a new connection, and reconnects when the
 * connection dies (unless `close`d).
 */
export class Client {
  readonly docs = new Map<string, A.Doc<any>>()
  private states = new Map<string, A.SyncState>()
  private waiting = new Map<string, { resolve: () => void; reject: (e: Error) => void }>()
  ws!: WebSocket
  private closed = false
  private t: T
  private token: string
  /** For the tests written against automerge-repo: `c.repo.find`, `c.repo.import`. */
  readonly repo = this

  constructor(t: T, token: string) {
    this.t = t
    this.token = token
  }

  async connect() {
    this.ws = new WebSocket(`ws://localhost:${this.t.port}/api/ws?token=${encodeURIComponent(this.token)}`)
    this.ws.on("message", (data) => this.receive(new Uint8Array(data as Buffer)))
    this.ws.once("close", () => { if (!this.closed) setTimeout(() => void this.connect().catch(() => {}), 50) })
    await new Promise((resolve, reject) => {
      this.ws.once("open", resolve)
      this.ws.once("error", reject)
    })
    for (const doc of this.docs.keys()) {
      this.states.set(doc, A.initSyncState())
      this.send(doc)
    }
  }

  /** Syncs a document from the server; fails if it's unavailable. */
  find<D = any>(docId: string): Promise<Handle<D>> {
    const h = new Handle<D>(this, docId)
    if (this.docs.has(docId)) return Promise.resolve(h)
    this.docs.set(docId, A.init())
    this.states.set(docId, A.initSyncState())
    const arrived = new Promise<Handle<D>>((resolve, reject) => this.waiting.set(docId, { resolve: () => resolve(h), reject }))
    this.send(docId)
    return arrived
  }

  /** A document of the device's own, sent up. */
  import<D = any>(bytes: Uint8Array, { docId }: { docId: string }): Handle<D> {
    this.docs.set(docId, A.load(bytes))
    this.states.set(docId, A.initSyncState())
    this.send(docId)
    return new Handle<D>(this, docId)
  }

  send(docId: string) {
    if (this.ws.readyState !== this.ws.OPEN) return
    const [state, message] = A.generateSyncMessage(this.docs.get(docId)!, this.states.get(docId)!)
    this.states.set(docId, state)
    if (message) this.ws.send(core.protocolMessage(docId, message))
  }

  private receive(bytes: Uint8Array) {
    const [type, docId, data] = core.readProtocolMessage(bytes)
    if (!this.docs.has(docId)) return
    if (type === "unavailable") {
      this.waiting.get(docId)?.reject(new Error(`Document ${docId} is unavailable`))
      this.waiting.delete(docId)
      this.docs.delete(docId)
      this.states.delete(docId)
      return
    }
    const [doc, state] = A.receiveSyncMessage(this.docs.get(docId)!, this.states.get(docId)!, data!)
    this.docs.set(docId, doc)
    this.states.set(docId, state)
    if (A.getHeads(doc).length) {
      this.waiting.get(docId)?.resolve()
      this.waiting.delete(docId)
    }
    this.send(docId)
  }

  close() {
    this.closed = true
    this.ws.close()
  }
  shutdown() { this.close() }
}

/** A device's client, connected to `/api/ws` with its token. */
export async function client(t: T, token: string) {
  const c = new Client(t, token)
  await c.connect()
  return c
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
export type DocumentId = string
