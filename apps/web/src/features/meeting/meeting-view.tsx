import {
  LockIcon,
  MessageSquareIcon,
  MonitorIcon,
  MonitorOffIcon,
  UsersIcon,
  Volume2Icon,
  XIcon,
} from 'lucide-react'
import { useState } from 'react'
import { useMe } from '@/features/auth/me'
import { useChat } from '@/features/chat/api'
import { Chat } from '@/features/chat/chat'
import { ReportPlace } from '@/features/moderation/report-dialog'
import { ModeToggle } from '@/shared/components/mode-toggle'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { PageBody } from '@/shared/components/shell/layout/page-body'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Badge } from '@/shared/components/ui/badge'
import { Button } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'
import type { Meeting } from './api'
import { LeaveButton } from './leave-button'
import { ButtonText, OwnControls, OwnNotices } from './own-controls'
import { People } from './people'
import { Pictures, Sounds } from './pictures'
import { useVisibleArea } from './use-visible-area'
import type { Visit } from './visit'

const CHAT_TEXTS = { muted: '你在这次会议中被禁言了' }

interface Props {
  meeting: Meeting
  visit: Visit
}

/** The meeting itself. */
export function MeetingView({ meeting, visit }: Props) {
  const { room, session, isSharing } = visit
  // One panel at a time stands beside the pictures, or in their place on phones
  const [panel, setPanel] = useState<'people' | 'chat'>()
  const path = `/meetings/${meeting.id}`
  const me = useMe()
  const chat = useChat(path)
  const area = useVisibleArea()
  /** The last message when the chat was closed. */
  const [seenId, setSeenId] = useState(0)
  const isChatOpen = panel === 'chat'
  const unread = isChatOpen
    ? 0
    : chat.messages.filter(
        ({ id, user_id }) => id > seenId && user_id !== me.id,
      ).length
  const show = (next: typeof panel) => {
    if (isChatOpen) setSeenId(chat.messages.at(-1)?.id ?? 0)
    setPanel(next)
  }
  return (
    <>
      <PageHeader
        title={meeting.name}
        tools={
          session?.is_locked && (
            <Badge variant="outline">
              <LockIcon />
              已锁定
            </Badge>
          )
        }
        actions={
          <>
            {me.role === 'guest' && <ModeToggle />}
            <ReportPlace path={path} place="会议" />
          </>
        }
      />
      <PageBody fill className="gap-3 py-3">
        <OwnNotices visit={visit} />
        {room?.state !== 'connected' && (
          <p role="status" className="text-sm text-muted-foreground">
            正在重新连接…
          </p>
        )}
        <div className="flex min-h-0 flex-1 gap-4">
          {/* Hidden pictures are not received */}
          <div
            className={cn(
              'flex min-h-0 min-w-0 flex-1',
              panel && 'max-lg:hidden',
            )}
          >
            <Pictures visit={visit} />
          </div>
          {panel === 'people' && session && (
            <aside className="flex min-h-0 w-full flex-col lg:w-80 lg:shrink-0 lg:border-l lg:pl-4">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold">参会者</h2>
                <IconButton
                  label="关闭参会者"
                  icon={XIcon}
                  onClick={() => show(undefined)}
                />
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto">
                <People
                  meetingId={meeting.id}
                  session={session}
                  visit={visit}
                />
              </div>
            </aside>
          )}
          {/* Only hidden, to keep an unfinished message. On phones a page of its own, in the part of the window that the keyboard leaves */}
          <div
            style={area}
            className={cn(
              'max-lg:fixed max-lg:inset-x-0 max-lg:top-(--visible-top) max-lg:z-40 max-lg:h-(--visible-height) max-lg:bg-background max-lg:*:rounded-none max-lg:*:border-0 lg:w-80 lg:shrink-0',
              !isChatOpen && 'hidden',
            )}
          >
            <Chat
              path={path}
              {...chat}
              // Without a connection the stay may be over, and with it the role
              isHost={!!room && session?.host_id === me.id}
              errorTexts={CHAT_TEXTS}
              tools={
                <IconButton
                  label="关闭聊天"
                  icon={XIcon}
                  onClick={() => show(undefined)}
                />
              }
            />
          </div>
        </div>
        <div className="flex flex-wrap items-center justify-center gap-2">
          <OwnControls visit={visit} />
          {'getDisplayMedia' in navigator.mediaDevices && (
            <Button
              variant="outline"
              disabled={!room && !isSharing}
              onClick={isSharing ? visit.stopSharing : visit.share}
            >
              {isSharing ? <MonitorOffIcon /> : <MonitorIcon />}
              <ButtonText>{isSharing ? '停止共享' : '共享屏幕'}</ButtonText>
            </Button>
          )}
          {room && !room.canPlaybackAudio && (
            <Button onClick={() => room.startAudio()}>
              <Volume2Icon />
              打开声音
            </Button>
          )}
          <Button
            variant="outline"
            aria-expanded={panel === 'people'}
            disabled={!session}
            onClick={() => show(panel === 'people' ? undefined : 'people')}
          >
            <UsersIcon />
            <ButtonText>参会者</ButtonText>
            {session?.people.length}
          </Button>
          <Button
            variant="outline"
            aria-expanded={isChatOpen}
            onClick={() => show(isChatOpen ? undefined : 'chat')}
          >
            <MessageSquareIcon />
            <ButtonText>聊天</ButtonText>
            {unread > 0 && (
              <Badge>
                {unread > 99 ? '99+' : unread}
                <span className="sr-only"> 条未读</span>
              </Badge>
            )}
          </Button>
          <LeaveButton meetingId={meeting.id} visit={visit} />
        </div>
      </PageBody>
      <Sounds visit={visit} />
    </>
  )
}
