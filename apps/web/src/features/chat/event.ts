export interface Message {
  id: number
  /** The others mark where a broadcast went live or ended. */
  kind: 'message' | 'live' | 'ended'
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
