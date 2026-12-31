import { useMutation } from '@tanstack/react-query'
import { CrownIcon, FlagIcon, LockIcon, LockOpenIcon } from 'lucide-react'
import { useState } from 'react'
import { useMe } from '@/features/auth/me'
import type { Target } from '@/features/moderation/api'
import { ReportDialog } from '@/features/moderation/report-dialog'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { Button } from '@/shared/components/ui/button'
import { http } from '@/shared/lib/http'
import type { Session } from './api'
import type { Visit } from './visit'

interface Props {
  meetingId: string
  session: Session
  visit: Visit
}

/** Who is there, with the controls of the host. */
export function People({ meetingId, session, visit }: Props) {
  const me = useMe()
  const { mutate, isPending } = useMutation({
    mutationFn: ([method, path, body]: [string, string, unknown?]) =>
      http(method, `/meetings/${meetingId}${path}`, body),
    onSettled: visit.read,
  })
  // Kept here, because a person can leave while being reported
  const [target, setTarget] = useState<Target>({})
  const [isReporting, setIsReporting] = useState(false)
  const isHost = session.host_id === me.id
  return (
    <div className="space-y-3">
      <ul aria-label="参会者" className="divide-y">
        {session.people.map(({ id, name, is_removable }) => (
          <li key={id} className="space-y-2 py-2 text-sm">
            <p className="flex items-center gap-1.5">
              <span className="truncate">
                {name}
                {id === me.id && '（我）'}
              </span>
              {id === session.host_id && (
                <span className="flex shrink-0 items-center gap-1 text-muted-foreground">
                  <CrownIcon className="size-3.5" />
                  主持人
                </span>
              )}
              {id !== me.id && (
                <IconButton
                  label={`举报 ${name}`}
                  icon={FlagIcon}
                  className="ml-auto"
                  onClick={() => {
                    setTarget({ user: id })
                    setIsReporting(true)
                  }}
                />
              )}
            </p>
            {isHost && id !== me.id && (
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={`静音 ${name}`}
                  disabled={isPending}
                  onClick={() => mutate(['POST', `/people/${id}/mute`])}
                >
                  静音
                </Button>
                <ConfirmDialog
                  trigger={
                    <Button
                      variant="outline"
                      size="sm"
                      aria-label={`让 ${name} 主持`}
                      disabled={isPending}
                    >
                      让对方主持
                    </Button>
                  }
                  title={`让 ${name} 主持会议？`}
                  description="之后由对方管理会议，你不再是主持人。"
                  action="移交"
                  onConfirm={() =>
                    mutate(['PATCH', '/session', { host_id: id }])
                  }
                />
                {is_removable && (
                  <ConfirmDialog
                    trigger={
                      <Button
                        variant="outline"
                        size="sm"
                        aria-label={`移出 ${name}`}
                        disabled={isPending}
                      >
                        移出
                      </Button>
                    }
                    title={`把 ${name} 移出会议？`}
                    description="这次会议结束前，对方不能再加入。"
                    action="移出"
                    onConfirm={() => mutate(['DELETE', `/people/${id}`])}
                  />
                )}
              </div>
            )}
          </li>
        ))}
      </ul>
      {isHost && (
        <div className="flex flex-wrap gap-2 border-t pt-3">
          <Button
            variant="outline"
            size="sm"
            disabled={isPending}
            onClick={() =>
              mutate(['PATCH', '/session', { is_locked: !session.is_locked }])
            }
          >
            {session.is_locked ? <LockOpenIcon /> : <LockIcon />}
            {session.is_locked ? '解除锁定' : '锁定会议'}
          </Button>
          <ConfirmDialog
            trigger={
              <Button variant="destructive" size="sm" disabled={isPending}>
                结束会议
              </Button>
            }
            title="结束所有人的会议？"
            description="所有人都会断开。链接仍然有效，之后可以再开会。"
            action="结束会议"
            onConfirm={() => mutate(['DELETE', '/session'])}
          />
        </div>
      )}
      <ReportDialog
        path={`/meetings/${meetingId}`}
        target={target}
        isOpen={isReporting}
        onOpenChange={setIsReporting}
      />
    </div>
  )
}
