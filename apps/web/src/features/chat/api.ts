import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { getFingerprint } from '@/shared/lib/fingerprint'
import { follow } from '@/shared/lib/follow'
import { http } from '@/shared/lib/http'
import type { ChatEvent, Message } from './event'

const MAX_MESSAGES = 200

/** The last messages of the room, kept up to date. Guests are counted by their fingerprint. */
export function useChat(roomId: string, isGuest: boolean) {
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
        `/rooms/${roomId}/messages${query}`,
        onEvent,
        controller.signal,
        // The room can close and open again before the page notices
        { onDisconnect: () => setIsConnected(false), canRegainAccess: true },
      )
    }
    void start()
    return () => controller.abort()
  }, [roomId, isGuest])

  return { messages, isConnected }
}

export const useSendMutation = (roomId: string) =>
  useMutation({
    mutationFn: (text: string) =>
      http('POST', `/rooms/${roomId}/messages`, { text }),
  })

export const useDeleteMessageMutation = (roomId: string) =>
  useMutation({
    mutationFn: (id: number) =>
      http('DELETE', `/rooms/${roomId}/messages/${id}`),
  })

const mutesKey = (roomId: string) => ['mutes', roomId]

/** Users who cannot write in the room; only for those who manage it. */
export const useMutesQuery = (roomId: string) =>
  useQuery({
    queryKey: mutesKey(roomId),
    queryFn: () =>
      http<{ id: string; username: string }[]>('GET', `/rooms/${roomId}/mutes`),
  })

export function useMuteMutation(roomId: string) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ userId, isMuted }: { userId: string; isMuted: boolean }) =>
      http(isMuted ? 'PUT' : 'DELETE', `/rooms/${roomId}/mutes/${userId}`),
    onSettled: () => client.invalidateQueries({ queryKey: mutesKey(roomId) }),
  })
}
