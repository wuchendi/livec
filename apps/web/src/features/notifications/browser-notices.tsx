import { useNavigate } from '@tanstack/react-router'
import { useEffect } from 'react'
import { follow } from '@/shared/lib/follow'
import type { Notice } from './events'
import { usePermission } from './permission'

/** Shows events as notifications of the browser, once the user has allowed them. Streamers get the reminders of their rooms. */
export function BrowserNotices() {
  const isGranted = usePermission() === 'granted'
  const navigate = useNavigate()
  useEffect(() => {
    if (!isGranted) return
    const stop = new AbortController()
    const show = ({ title, text, room, event, at_ms }: Notice) => {
      try {
        // The tag keeps several open pages from showing the same twice
        const tag = `${event} ${room?.id} ${at_ms}`
        const notification = new Notification(title, { body: text, tag })
        notification.onclick = () => {
          window.focus()
          notification.close()
          if (event === 'report.create') void navigate({ to: '/moderation' })
          else if (room && event === 'broadcast.remind')
            void navigate({
              to: '/studio/$roomId',
              params: { roomId: room.id },
            })
          else if (room)
            void navigate({ to: '/rooms/$roomId', params: { roomId: room.id } })
        }
      } catch {
        // Browsers on Android have the constructor but refuse it
      }
    }
    void follow<Notice>('/notifications/events', show, stop.signal)
    return () => stop.abort()
  }, [isGranted, navigate])
  return null
}
