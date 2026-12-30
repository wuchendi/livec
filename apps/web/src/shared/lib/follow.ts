import { HttpError } from './http'

/** The service sends something at least every 15 s. */
const SILENCE_MS = 40_000

/** Reads one connection until it ends; the service ends it every few minutes. */
async function readOnce<Event>(
  path: string,
  onEvent: (event: Event) => void,
  signal: AbortSignal,
) {
  const connection = new AbortController()
  const stop = () => connection.abort()
  signal.addEventListener('abort', stop)
  let timer = setTimeout(stop, SILENCE_MS)
  try {
    // `EventSource` would hide why the service refuses
    const response = await fetch(`/api${path}`, {
      signal: connection.signal,
    })
    if (!response.ok || !response.body) throw new HttpError(response.status, '')
    const reader = response.body
      .pipeThrough(new TextDecoderStream())
      .getReader()
    let rest = ''
    while (true) {
      const { done, value } = await reader.read()
      if (done) return
      clearTimeout(timer)
      timer = setTimeout(stop, SILENCE_MS)
      const lines = (rest + value).split('\n')
      rest = lines.pop()!
      for (const line of lines)
        if (line.startsWith('data: ')) onEvent(JSON.parse(line.slice(6)))
    }
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', stop)
  }
}

interface Options {
  onDisconnect?: () => void
  /** Whether to ask again after a 403. */
  canRegainAccess?: boolean
}

/** Follows the events of the service at a path, reconnecting until `signal` aborts or the service refuses. */
export async function follow<Event>(
  path: string,
  onEvent: (event: Event) => void,
  signal: AbortSignal,
  { onDisconnect, canRegainAccess = false }: Options = {},
) {
  const refusals = canRegainAccess ? [401, 404] : [401, 403, 404]

  while (!signal.aborted) {
    try {
      await readOnce(path, onEvent, signal)
    } catch (error) {
      if (signal.aborted) return
      onDisconnect?.()
      // The session ended, the role changed or the room is gone; other requests report it
      if (error instanceof HttpError && refusals.includes(error.status)) return
    }
    // Spreads out clients that lost the service at the same moment
    await new Promise((resolve) =>
      setTimeout(resolve, 500 + Math.random() * 2000),
    )
  }
}
