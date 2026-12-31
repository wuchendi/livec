import {
  LockIcon,
  LogOutIcon,
  MonitorIcon,
  MonitorOffIcon,
  UsersIcon,
  Volume2Icon,
  XIcon,
} from 'lucide-react'
import { useState } from 'react'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { PageBody } from '@/shared/components/shell/layout/page-body'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Badge } from '@/shared/components/ui/badge'
import { Button } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'
import type { Meeting } from './api'
import { ButtonText, OwnControls, OwnNotices } from './own-controls'
import { People } from './people'
import { Pictures, Sounds } from './pictures'
import type { Visit } from './visit'

interface Props {
  meeting: Meeting
  visit: Visit
}

/** The meeting itself. */
export function MeetingView({ meeting, visit }: Props) {
  const { room, session, isSharing } = visit
  // One panel at a time stands beside the pictures, or in their place on phones
  const [isPanelOpen, setIsPanelOpen] = useState(false)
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
              isPanelOpen && 'max-lg:hidden',
            )}
          >
            <Pictures visit={visit} />
          </div>
          {isPanelOpen && session && (
            <aside className="flex min-h-0 w-full flex-col lg:w-80 lg:shrink-0 lg:border-l lg:pl-4">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold">参会者</h2>
                <IconButton
                  label="关闭参会者"
                  icon={XIcon}
                  onClick={() => setIsPanelOpen(false)}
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
            aria-expanded={isPanelOpen}
            disabled={!session}
            onClick={() => setIsPanelOpen(!isPanelOpen)}
          >
            <UsersIcon />
            <ButtonText>参会者</ButtonText>
            {session?.people.length}
          </Button>
          <Button variant="destructive" onClick={visit.leave}>
            <LogOutIcon />
            <ButtonText>离开</ButtonText>
          </Button>
        </div>
      </PageBody>
      <Sounds visit={visit} />
    </>
  )
}
