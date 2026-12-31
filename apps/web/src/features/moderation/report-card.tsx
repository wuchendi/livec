import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { toast } from 'sonner'
import { useMe } from '@/features/auth/me'
import { useDeleteMessageMutation, useMuteMutation } from '@/features/chat/api'
import { useEndBroadcastMutation } from '@/features/rooms/api'
import { useBanUserMutation } from '@/features/users/api'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Badge } from '@/shared/components/ui/badge'
import { Button } from '@/shared/components/ui/button'
import { formatDate } from '@/shared/lib/format'
import type { Report } from './api'
import { OUTCOME_LABELS, REPORT_KINDS, useSettleMutation } from './api'

export function ReportCard({ report }: { report: Report }) {
  const settle = useSettleMutation()
  const { id, outcome, settled_ms } = report
  return (
    <li className="space-y-3 rounded-lg border p-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Badge variant="secondary">{REPORT_KINDS[report.kind]}</Badge>
        {(report.kind === 'message' || report.kind === 'user') && (
          <span className="text-muted-foreground">
            {REPORT_KINDS[report.room_id ? 'room' : 'meeting']}
          </span>
        )}
        {report.room_id ? (
          <Link
            to="/rooms/$roomId"
            params={{ roomId: report.room_id }}
            className="min-w-0 truncate font-medium hover:underline"
          >
            {report.room}
          </Link>
        ) : (
          <span className="min-w-0 truncate font-medium">{report.room}</span>
        )}
        <time className="ml-auto text-muted-foreground">
          {formatDate(report.at_ms)}
        </time>
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
        {report.username && <Row label="被举报人">{report.username}</Row>}
        {report.message && <Row label="消息内容">{report.message}</Row>}
        <Row label="原因">{report.reason}</Row>
        <Row label="举报人">{report.reporter}</Row>
        {outcome && settled_ms !== null && (
          <Row label="结果">
            {`${OUTCOME_LABELS[outcome]}（${report.settled_by}，${formatDate(settled_ms)}）`}
          </Row>
        )}
      </dl>
      {!outcome && (
        <div className="flex flex-wrap gap-2">
          <Measures report={report} />
          <div className="ml-auto flex gap-2">
            <Button
              variant="outline"
              size="sm"
              disabled={settle.isPending}
              onClick={() => settle.mutate({ id, outcome: 'dismissed' })}
            >
              驳回
            </Button>
            <Button
              size="sm"
              disabled={settle.isPending}
              onClick={() => settle.mutate({ id, outcome: 'acted' })}
            >
              已处理
            </Button>
          </div>
        </div>
      )}
    </li>
  )
}

const Row = ({ label, children }: { label: string; children: ReactNode }) => (
  <>
    <dt className="text-muted-foreground">{label}</dt>
    <dd className="wrap-anywhere whitespace-pre-wrap">{children}</dd>
  </>
)

/** What an admin can do about the object of a report. None of it settles the report.
 * The chat of a meeting is only for those who are there. */
function Measures({ report }: { report: Report }) {
  const me = useMe()
  const { room_id: roomId } = report
  const remove = useDeleteMessageMutation(`/rooms/${roomId}`)
  const mute = useMuteMutation(`/rooms/${roomId}`)
  const ban = useBanUserMutation()
  const end = useEndBroadcastMutation()
  const { message_id: messageId, user_id: userId, username, room } = report
  const done = (text: string) => ({ onSuccess: () => toast.success(text) })
  return (
    <>
      {roomId && messageId !== null && (
        <Measure
          title="删除这条消息？"
          description="所有人都不会再看到它，不能恢复。"
          action="删除消息"
          onConfirm={() => remove.mutate(messageId, done('消息已删除'))}
        />
      )}
      {userId && userId !== me.id && (
        <>
          {roomId && (
            <Measure
              title={`在“${room}”禁言 ${username}？`}
              description="对方不能再在这个房间发消息，可以在房间的聊天里解除。"
              action="禁言"
              onConfirm={() =>
                mute.mutate({ userId, isMuted: true }, done('已禁言'))
              }
            />
          )}
          <Measure
            title={`封禁用户“${username}”？`}
            description="对方会立即退出登录、停止直播、离开连麦和会议，解封之前不能再登录。"
            action="封禁"
            onConfirm={() =>
              ban.mutate({ id: userId, isBanned: true }, done('已封禁'))
            }
          />
        </>
      )}
      {roomId && report.kind === 'room' && (
        <Measure
          title={`结束“${room}”的直播？`}
          description="推流会立即断开，主播会看到是管理员停止的。主播之后仍然可以重新开播。"
          action="结束直播"
          onConfirm={() => end.mutate(roomId, done('直播已结束'))}
        />
      )}
    </>
  )
}

interface MeasureProps {
  title: string
  description: string
  action: string
  onConfirm: () => void
}

const Measure = (props: MeasureProps) => (
  <ConfirmDialog
    {...props}
    trigger={
      <Button variant="outline" size="sm">
        {props.action}
      </Button>
    }
  />
)
