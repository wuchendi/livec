import { EllipsisIcon, SendIcon, XIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { useMe, useMeOrGuest } from '@/features/auth/me'
import { SignInLink } from '@/features/auth/sign-in-link'
import type { Target } from '@/features/moderation/api'
import { ReportDialog } from '@/features/moderation/report-dialog'
import { Button } from '@/shared/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/shared/components/ui/dropdown-menu'
import { Input } from '@/shared/components/ui/input'
import {
  useDeleteMessageMutation,
  useMuteMutation,
  useMutesQuery,
  useSendMutation,
} from './api'
import type { Message } from './event'

const MARKS = { live: '直播开始', ended: '直播结束' }

const timeOf = (ms: number) =>
  new Date(ms).toLocaleTimeString('zh-CN', {
    hour: '2-digit',
    minute: '2-digit',
  })
const dayOf = (ms: number) =>
  new Date(ms).toLocaleDateString('zh-CN', { month: 'long', day: 'numeric' })

interface Props {
  /** Address of the room or meeting, such as `/rooms/<id>`. */
  path: string
  messages: Message[]
  isConnected: boolean
  isHost: boolean
  /** Stands in the header. */
  tools?: ReactNode
  /** Texts for error codes that differ from the usual ones. */
  errorTexts?: Record<string, string>
}

/** The chat of a room or meeting. Fills the height of its container. */
export function Chat({
  path,
  messages,
  isConnected,
  isHost,
  tools,
  errorTexts,
}: Props) {
  const me = useMeOrGuest()
  const send = useSendMutation(path, errorTexts)
  const [text, setText] = useState('')
  const list = useRef<HTMLUListElement>(null)
  const isAtEnd = useRef(true)
  // Kept here, because a message can disappear while it is reported
  const [target, setTarget] = useState<Target>({})
  const [isReporting, setIsReporting] = useState(false)

  // Follows new messages unless the reader scrolled up
  const follow = () => {
    if (isAtEnd.current && list.current)
      list.current.scrollTop = list.current.scrollHeight
  }
  // biome-ignore lint/correctness/useExhaustiveDependencies: new messages change the height
  useLayoutEffect(follow, [messages])
  // So does a keyboard that opens, and a chat that was hidden
  // biome-ignore lint/correctness/useExhaustiveDependencies: it reads only refs
  useEffect(() => {
    const observer = new ResizeObserver(follow)
    observer.observe(list.current!)
    return () => observer.disconnect()
  }, [])

  return (
    <section
      aria-label="聊天"
      className="flex h-full min-h-0 flex-col rounded-lg border"
    >
      <header className="flex h-10 items-center justify-between border-b px-3">
        <h2 className="text-sm font-medium">聊天</h2>
        {tools}
      </header>
      {isHost && <MutedUsers path={path} />}
      <ul
        ref={list}
        className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 py-2 text-sm"
        onScroll={({ currentTarget: el }) => {
          // Hidden
          if (!el.clientHeight) return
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
                  {me && (
                    <MessageActions
                      path={path}
                      isHost={isHost}
                      message={message}
                      onReport={(target) => {
                        setTarget(target)
                        setIsReporting(true)
                      }}
                    />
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
      {me ? (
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
      ) : (
        <div className="border-t p-2">
          <SignInLink className="w-full">登录后发言</SignInLink>
        </div>
      )}
      <ReportDialog
        path={path}
        target={target}
        isOpen={isReporting}
        onOpenChange={setIsReporting}
      />
    </section>
  )
}

const Divider = ({ children }: { children: ReactNode }) => (
  <li className="flex items-center gap-2 py-1 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">
    {children}
  </li>
)

interface ActionsProps {
  path: string
  isHost: boolean
  message: Message
  onReport: (target: Target) => void
}

/** Everybody takes back own messages and reports others; hosts also delete those and mute their authors. */
function MessageActions({ path, isHost, message, onReport }: ActionsProps) {
  const me = useMe()
  const remove = useDeleteMessageMutation(path)
  const { user_id: userId, username } = message
  const isOwn = userId === me.id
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
        {(isHost || isOwn) && (
          <DropdownMenuItem onClick={() => remove.mutate(message.id)}>
            {isOwn ? '撤回消息' : '删除消息'}
          </DropdownMenuItem>
        )}
        {isHost && userId && !isOwn && (
          <MuteItem path={path} userId={userId} username={username} />
        )}
        {!isOwn && (
          <DropdownMenuItem onClick={() => onReport({ message: message.id })}>
            举报消息
          </DropdownMenuItem>
        )}
        {userId && !isOwn && (
          <DropdownMenuItem onClick={() => onReport({ user: userId })}>
            举报 {username}
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

interface MuteProps {
  path: string
  userId: string
  username: string
}

function MuteItem({ path, userId, username }: MuteProps) {
  const { data: muted = [] } = useMutesQuery(path)
  const mute = useMuteMutation(path)
  if (muted.some((user) => user.id === userId)) return null
  return (
    <DropdownMenuItem onClick={() => mute.mutate({ userId, isMuted: true })}>
      禁言 {username}
    </DropdownMenuItem>
  )
}

function MutedUsers({ path }: { path: string }) {
  const { data: muted = [] } = useMutesQuery(path)
  const { mutate } = useMuteMutation(path)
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
