import { TimerIcon } from 'lucide-react'
import { useMeOrGuest } from '@/features/auth/me'
import type { Room } from '@/features/rooms/api'
import { useUpdateRoomMutation } from '@/features/rooms/api'
import { Button } from '@/shared/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/shared/components/ui/dropdown-menu'
import { useChat } from './api'
import { Chat } from './chat'
import { PAUSES, pauseText } from './pause'

/** The chat of a room, with its pause between messages. */
export function RoomChat({ room }: { room: Room }) {
  const path = `/rooms/${room.id}`
  const chat = useChat(path, !useMeOrGuest())
  const pause = room.chat_pause_seconds
  return (
    <Chat
      path={path}
      {...chat}
      isHost={room.can_manage}
      tools={
        room.can_manage ? (
          <PauseMenu room={room} />
        ) : (
          pause > 0 && (
            <span className="text-xs text-muted-foreground">
              慢速模式：每 {pauseText(pause)}可发一条
            </span>
          )
        )
      }
    />
  )
}

/** Lets the host choose how long people wait between two messages. */
function PauseMenu({ room }: { room: Room }) {
  const update = useUpdateRoomMutation()
  const pause = room.chat_pause_seconds
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button
            variant={pause ? 'secondary' : 'ghost'}
            size="xs"
            title="限制每个人发消息的间隔，主播不受限制"
          />
        }
      >
        <TimerIcon />
        慢速模式{pause > 0 && `：${pauseText(pause)}`}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup
          value={pause}
          onValueChange={(seconds: number) =>
            update.mutate({ id: room.id, chat_pause_seconds: seconds })
          }
        >
          {PAUSES.map((seconds) => (
            <DropdownMenuRadioItem key={seconds} value={seconds} closeOnClick>
              {pauseText(seconds)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
