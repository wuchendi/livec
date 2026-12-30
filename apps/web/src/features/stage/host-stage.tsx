import { VideoIcon } from 'lucide-react'
import { Consent } from '@/features/effects/consent'
import { EffectsDialog } from '@/features/effects/effects-dialog'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Button } from '@/shared/components/ui/button'
import type { Member } from './api'
import { requestHostTicket, useDecideMutation, useMembersQuery } from './api'
import { StageView } from './stage-view'
import { useStage } from './use-stage'

/** The streamer's own place on stage. */
export function HostStage({ roomId }: { roomId: string }) {
  const { room, devices, join, leave } = useStage()
  if (!room || !devices) {
    const proceed = devices?.camera.proceed
    return (
      <div className="space-y-3">
        {proceed && <Consent onProceed={proceed} />}
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            disabled={join.isPending}
            onClick={() => join.mutate(() => requestHostTicket(roomId))}
          >
            <VideoIcon />
            {join.isPending ? '正在上台…' : '打开摄像头上台'}
          </Button>
          {join.isPending && (
            <Button variant="outline" onClick={leave}>
              取消
            </Button>
          )}
          <EffectsDialog isDisabled={join.isPending} />
        </div>
      </div>
    )
  }
  return (
    <StageView room={room} devices={devices}>
      <ConfirmDialog
        trigger={
          <Button variant="outline" size="sm">
            下台
          </Button>
        }
        title="暂时下台？"
        description="观众会看到主播暂时离开。30 秒内没有回来，直播会自动结束。"
        action="下台"
        onConfirm={leave}
      />
    </StageView>
  )
}

/** Requests to accept, and guests on stage. */
export function Guests({ roomId }: { roomId: string }) {
  const { data: members = [] } = useMembersQuery(roomId)
  const { mutate, isPending } = useDecideMutation(roomId)
  if (members.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        还没有人申请。观众可以在直播间页面申请上台。
      </p>
    )
  }
  const button = (
    { id, name }: Member,
    decision: Parameters<typeof mutate>[0]['decision'],
    label: string,
  ) => (
    <Button
      variant={decision === 'accept' ? 'default' : 'outline'}
      size="sm"
      aria-label={`${label} ${name}`}
      disabled={isPending}
      onClick={() => mutate({ id, decision })}
    >
      {label}
    </Button>
  )
  return (
    <ul className="divide-y">
      {members.map((member) => (
        <li key={member.id} className="flex items-center gap-2 py-2 text-sm">
          <span className="min-w-0 truncate">{member.name}</span>
          <span className="shrink-0 text-muted-foreground">
            {member.status === 'accepted' ? '在台上' : '申请上台'}
          </span>
          <span className="ml-auto flex shrink-0 gap-2">
            {member.status === 'accepted' ? (
              <>
                {button(member, 'mute', '静音')}
                {button(member, 'dismiss', '请下台')}
              </>
            ) : (
              <>
                {button(member, 'accept', '同意')}
                {button(member, 'dismiss', '拒绝')}
              </>
            )}
          </span>
        </li>
      ))}
    </ul>
  )
}
