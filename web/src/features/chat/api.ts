import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { http } from '@/shared/lib/http'
import type { Message } from './follow'
import { followChat } from './follow'

const MAX_MESSAGES = 200

/** The messages of the current broadcast, kept up to date. */
export function useChat(roomId: string) {
  const [messages, setMessages] = useState<Message[]>([])
  const [isConnected, setIsConnected] = useState(false)

  useEffect(() => {
    const controller = new AbortController()
    void followChat(
      roomId,
      (event) => {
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
      },
      () => setIsConnected(false),
      controller.signal,
    )
    return () => controller.abort()
  }, [roomId])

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
