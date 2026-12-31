import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { getFingerprint } from '@/shared/lib/fingerprint'
import { follow } from '@/shared/lib/follow'
import { http } from '@/shared/lib/http'
import type { ChatEvent, Message } from './event'

const MAX_MESSAGES = 200

/** The last messages below the address of a room or meeting, kept up to date. Rooms count guests by their fingerprint. */
export function useChat(path: string, isGuest = false) {
  const [messages, setMessages] = useState<Message[]>([])
  const [isConnected, setIsConnected] = useState(false)

  useEffect(() => {
    const controller = new AbortController()
    const onEvent = (event: ChatEvent) => {
      if (event.type === 'history') {
        setMessages(event.messages)
        setIsConnected(true)
      } else if (event.type === 'delete') {
        setMessages((shown) => shown.filter(({ id }) => id !== event.id))
      } else {
        const { message } = event
        setMessages((shown) =>
          [...shown.filter(({ id }) => id !== message.id), message]
            .sort((a, b) => a.id - b.id)
            .slice(-MAX_MESSAGES),
        )
      }
    }
    async function start() {
      const query = isGuest ? `?visitor=${await getFingerprint()}` : ''
      await follow(
        `${path}/messages${query}`,
        onEvent,
        controller.signal,
        // The room can close and open again before the page notices
        { onDisconnect: () => setIsConnected(false), canRegainAccess: true },
      )
    }
    void start()
    return () => controller.abort()
  }, [path, isGuest])

  return { messages, isConnected }
}

/** `texts` replace those for error codes. */
export const useSendMutation = (path: string, texts?: Record<string, string>) =>
  useMutation({
    meta: { texts },
    mutationFn: (text: string) => http('POST', `${path}/messages`, { text }),
  })

export const useDeleteMessageMutation = (path: string) =>
  useMutation({
    mutationFn: (id: number) => http('DELETE', `${path}/messages/${id}`),
  })

const mutesKey = (path: string) => ['mutes', path]

/** Users who cannot write; only for hosts. */
export const useMutesQuery = (path: string) =>
  useQuery({
    queryKey: mutesKey(path),
    queryFn: () =>
      http<{ id: string; username: string }[]>('GET', `${path}/mutes`),
  })

export function useMuteMutation(path: string) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ userId, isMuted }: { userId: string; isMuted: boolean }) =>
      http(isMuted ? 'PUT' : 'DELETE', `${path}/mutes/${userId}`),
    onSettled: () => client.invalidateQueries({ queryKey: mutesKey(path) }),
  })
}
