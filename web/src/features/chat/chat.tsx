import { EllipsisIcon, SendIcon, XIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { Fragment, useLayoutEffect, useRef, useState } from 'react'
import { useMe } from '@/features/auth/me'
import type { Room } from '@/features/rooms/api'
import { Button } from '@/shared/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/shared/components/ui/dropdown-menu'
import { Input } from '@/shared/components/ui/input'
import {
  useChat,
  useDeleteMessageMutation,
  useMuteMutation,
  useMutesQuery,
  useSendMutation,
} from './api'
import type { Message } from './follow'

const MARKS = { live: '直播开始', ended: '直播结束' }

const timeOf = (ms: number) =>
  new Date(ms).toLocaleTimeString('zh-CN', {
    hour: '2-digit',
    minute: '2-digit',
  })
const dayOf = (ms: number) =>
  new Date(ms).toLocaleDateString('zh-CN', { month: 'long', day: 'numeric' })

/** Fills the height of its container. */
export function Chat({ room }: { room: Room }) {
  const { messages, isConnected } = useChat(room.id)
  const send = useSendMutation(room.id)
  const [text, setText] = useState('')
  const list = useRef<HTMLUListElement>(null)
  const isAtEnd = useRef(true)

  // Follows new messages unless the reader scrolled up
  // biome-ignore lint/correctness/useExhaustiveDependencies: new messages change the height
  useLayoutEffect(() => {
    if (isAtEnd.current && list.current)
      list.current.scrollTop = list.current.scrollHeight
  }, [messages])

  return (
    <section
      aria-label="聊天"
      className="flex h-full min-h-0 flex-col rounded-lg border"
    >
      <h2 className="border-b px-3 py-2 text-sm font-medium">聊天</h2>
      {room.can_manage && <MutedUsers roomId={room.id} />}
      <ul
        ref={list}
        className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 py-2 text-sm"
        onScroll={({ currentTarget: el }) => {
          isAtEnd.current =
            el.scrollHeight - el.scrollTop - el.clientHeight < 40
        }}
      >
        {messages.map((message, index) => {
          const day = dayOf(message.at_ms)
          const before = messages[index - 1]?.at_ms ?? Date.now()
          return (
            <Fragment key={message.id}>
              {day !== dayOf(before) && <Divider>{day}</Divider>}
              {message.kind === 'message' ? (
                <li className="group flex items-start gap-1">
                  <p className="min-w-0 flex-1 wrap-anywhere">
                    <span className="text-muted-foreground">
                      {message.username}：
                    </span>
                    {message.text}
                  </p>
                  {room.can_manage && (
                    <MessageActions roomId={room.id} message={message} />
                  )}
                </li>
              ) : (
                <Divider>
                  {`${MARKS[message.kind]} ${timeOf(message.at_ms)}`}
                </Divider>
              )}
            </Fragment>
          )
        })}
        {messages.length === 0 && (
          <li className="py-6 text-center text-muted-foreground">
            {isConnected ? '还没有人说话' : '正在连接…'}
          </li>
        )}
      </ul>
      {messages.length > 0 && !isConnected && (
        <p role="status" className="px-3 pb-1 text-xs text-muted-foreground">
          正在重新连接…
        </p>
      )}
      <form
        className="flex gap-2 border-t p-2"
        onSubmit={(event) => {
          event.preventDefault()
          if (!text.trim() || send.isPending) return
          isAtEnd.current = true
          setText('')
          // A refused message comes back, unless the next one is begun
          send.mutate(text.trim(), {
            onError: () => setText((next) => next || text),
          })
        }}
      >
        <Input
          value={text}
          onChange={(event) => setText(event.target.value)}
          aria-label="消息"
          placeholder="说点什么"
          autoComplete="off"
          maxLength={200}
        />
        <Button
          type="submit"
          size="icon"
          aria-label="发送"
          disabled={send.isPending}
        >
          <SendIcon />
        </Button>
      </form>
    </section>
  )
}

const Divider = ({ children }: { children: ReactNode }) => (
  <li className="flex items-center gap-2 py-1 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">
    {children}
  </li>
)

interface ActionsProps {
  roomId: string
  message: Message
}

function MessageActions({ roomId, message }: ActionsProps) {
  const me = useMe()
  const { data: muted = [] } = useMutesQuery(roomId)
  const remove = useDeleteMessageMutation(roomId)
  const mute = useMuteMutation(roomId)
  const { user_id: userId, username } = message
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={`管理 ${username} 的消息`}
            className="pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100"
          />
        }
      >
        <EllipsisIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onClick={() => remove.mutate(message.id)}>
          删除消息
        </DropdownMenuItem>
        {userId &&
          userId !== me.id &&
          !muted.some((user) => user.id === userId) && (
            <DropdownMenuItem
              onClick={() => mute.mutate({ userId, isMuted: true })}
            >
              禁言 {username}
            </DropdownMenuItem>
          )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function MutedUsers({ roomId }: { roomId: string }) {
  const { data: muted = [] } = useMutesQuery(roomId)
  const { mutate } = useMuteMutation(roomId)
  if (muted.length === 0) return null
  return (
    <div className="flex max-h-20 flex-wrap items-center gap-1 overflow-y-auto border-b px-3 py-2 text-xs">
      <span className="text-muted-foreground">已禁言</span>
      {muted.map(({ id, username }) => (
        <Button
          key={id}
          variant="outline"
          size="xs"
          aria-label={`解除禁言 ${username}`}
          title="解除禁言"
          onClick={() => mutate({ userId: id, isMuted: false })}
        >
          {username}
          <XIcon />
        </Button>
      ))}
    </div>
  )
}
