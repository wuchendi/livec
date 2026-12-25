import { HttpError } from '@/shared/lib/http'
import { useSession } from '@/shared/lib/session'

export interface Message {
  id: number
  /** Missing once the user is deleted. */
  user_id: string | null
  username: string
  text: string
  at_ms: number
}

export type ChatEvent =
  | { type: 'history'; messages: Message[] }
  | { type: 'message'; message: Message }
  | { type: 'delete'; id: number }

/** The service sends something at least every 15 s. */
const SILENCE_MS = 40_000

/** Reads one connection until it ends; the service ends it every few minutes. */
async function readOnce(
  roomId: string,
  onEvent: (event: ChatEvent) => void,
  signal: AbortSignal,
) {
  const connection = new AbortController()
  const stop = () => connection.abort()
  signal.addEventListener('abort', stop)
  let timer = setTimeout(stop, SILENCE_MS)
  try {
    const { token } = useSession.getState()
    // `EventSource` cannot send the token in a header
    const response = await fetch(`/api/rooms/${roomId}/messages`, {
      headers: { Authorization: `Bearer ${token}` },
      signal: connection.signal,
    })
    if (!response.ok || !response.body)
      throw new HttpError(response.status, 'chat refused')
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

/** Follows the chat of a room, reconnecting until `signal` aborts. */
export async function followChat(
  roomId: string,
  onEvent: (event: ChatEvent) => void,
  onDisconnect: () => void,
  signal: AbortSignal,
) {
  while (!signal.aborted) {
    try {
      await readOnce(roomId, onEvent, signal)
    } catch (error) {
      if (signal.aborted) return
      onDisconnect()
      // The room is gone or the session ended; other requests report it
      if (error instanceof HttpError && [401, 404].includes(error.status))
        return
    }
    // Spreads out clients that lost the service at the same moment
    await new Promise((resolve) =>
      setTimeout(resolve, 500 + Math.random() * 2000),
    )
  }
}
