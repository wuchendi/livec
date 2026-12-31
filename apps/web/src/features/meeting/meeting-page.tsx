import { useMutation } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { MeContext, useMe, useMeOrGuest } from '@/features/auth/me'
import { SignInLink } from '@/features/auth/sign-in-link'
import { Field } from '@/shared/components/field'
import { LoadError } from '@/shared/components/load-error'
import { ModeToggle } from '@/shared/components/mode-toggle'
import { Notice } from '@/shared/components/notice'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button, buttonVariants } from '@/shared/components/ui/button'
import { explainCode } from '@/shared/lib/explain'
import { HttpError } from '@/shared/lib/http'
import type { Meeting } from './api'
import {
  useEnterMeetingMutation,
  useMeetingQuery,
  useNameGuestMutation,
} from './api'
import { MeetingView } from './meeting-view'
import { Preparation } from './preparation'
import { useLiveKitQuery, useVisit } from './use-visit'
import type { LiveKit } from './visit'

/** A meeting, from its link to the end. */
export function MeetingPage({ meetingId }: { meetingId: string }) {
  const { data: meeting, error, refetch } = useMeetingQuery(meetingId)
  const livekit = useLiveKitQuery()
  const user = useMeOrGuest()
  if (meeting?.me && !meeting.needs_password && livekit.data)
    return (
      // Only an installation with co-hosting has meetings
      <MeContext value={user ?? { ...meeting.me, cohost: true }}>
        <MeetingVisit
          meeting={meeting}
          livekit={livekit.data}
          onRefresh={refetch}
        />
      </MeContext>
    )
  const failure = meeting ? livekit.error : error
  return (
    <>
      <Header title={meeting?.name ?? '会议'} />
      {failure ? (
        <LoadError
          title="打不开这个会议"
          error={failure}
          onRetry={meeting ? livekit.refetch : refetch}
        />
      ) : meeting && !meeting.me ? (
        <NameForm meetingId={meetingId} />
      ) : meeting?.needs_password ? (
        <EntryForm meetingId={meetingId} />
      ) : (
        <Loading />
      )}
    </>
  )
}

/** Users have the choice of the theme and their account in the navigation. */
function Header({ title }: { title: string }) {
  const me = useMeOrGuest()
  const isGuest = !me || me.role === 'guest'
  return (
    <PageHeader
      title={title}
      actions={
        isGuest && (
          <>
            <ModeToggle />
            <SignInLink>登录</SignInLink>
          </>
        )
      }
    />
  )
}

const Loading = () => (
  <p role="status" className="py-16 text-center text-sm text-muted-foreground">
    正在加载…
  </p>
)

function NameForm({ meetingId }: { meetingId: string }) {
  const name = useNameGuestMutation(meetingId)
  return (
    <Notice
      title="加入会议"
      description="输入姓名就可以加入，不需要账号。你的姓名前面会标明“访客”。"
    >
      <form
        className="w-full space-y-4 text-left"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          name.mutate(String(data.get('name')))
        }}
      >
        <Field
          id="meeting-guest-name"
          label="你的姓名"
          name="name"
          autoComplete="name"
          maxLength={20}
          required
        />
        <Button type="submit" className="w-full" disabled={name.isPending}>
          下一步
        </Button>
      </form>
    </Notice>
  )
}

function EntryForm({ meetingId }: { meetingId: string }) {
  const enter = useEnterMeetingMutation(meetingId)
  return (
    <Notice title="这个会议需要密码" description="请向发给你链接的人索取密码">
      <form
        className="w-full space-y-4 text-left"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          enter.mutate(String(data.get('password')))
        }}
      >
        <Field
          id="meeting-entry-password"
          label="会议密码"
          name="password"
          type="password"
          autoComplete="off"
          maxLength={64}
          required
        />
        <Button type="submit" className="w-full" disabled={enter.isPending}>
          下一步
        </Button>
      </form>
    </Notice>
  )
}

interface VisitProps {
  meeting: Meeting
  livekit: LiveKit
  /** Reads the meeting again, which may need a password now. */
  onRefresh: () => unknown
}

function MeetingVisit({ meeting, livekit, onRefresh }: VisitProps) {
  const visit = useVisit(livekit, meeting.id)
  const join = useMutation({
    mutationFn: async () => visit!.join(),
    onError: (error) => {
      if (
        error instanceof HttpError &&
        ['meeting_password', 'signed_out'].includes(error.code)
      )
        onRefresh()
    },
  })
  if (visit?.step === 'joined')
    return <MeetingView meeting={meeting} visit={visit} />
  return (
    <>
      <Header title={meeting.name} />
      {!visit ? (
        <Loading />
      ) : visit.step === 'over' ? (
        <Goodbye
          end={visit.end}
          onReturn={() => {
            onRefresh()
            visit.open()
          }}
          onContinue={() => {
            visit.open()
            join.mutate()
          }}
        />
      ) : (
        <Preparation visit={visit} onJoin={() => join.mutate()} />
      )}
    </>
  )
}

const ENDS: Record<string, { title: string; description: string }> = {
  left: { title: '你已离开会议', description: '用同一个链接可以再加入' },
  replaced: {
    title: '会议已在另一个页面打开',
    description: '同一个人只能在一个页面里开会',
  },
  banned: { title: '你已断开会议', description: explainCode('banned') },
  meeting_removed: {
    title: '你被移出了会议',
    description: explainCode('meeting_removed'),
  },
  meeting_ended: {
    title: '会议已结束',
    description: '链接仍然有效，下次开会还可以用',
  },
  meeting_not_found: {
    title: '会议已删除',
    description: '这个链接不能再用了',
  },
}
/** Joining again is refused. */
const FINAL = ['banned', 'meeting_removed', 'meeting_not_found']

interface GoodbyeProps {
  end: string
  onReturn: () => void
  onContinue: () => void
}

/** Tells why the meeting is over for this person. */
function Goodbye({ end, onReturn, onContinue }: GoodbyeProps) {
  const isGuest = useMe().role === 'guest'
  const { title, description } = ENDS[end] ?? {
    title: '你已断开会议',
    description: explainCode(end),
  }
  return (
    <Notice title={title} description={description}>
      {end === 'replaced' ? (
        <Button onClick={onContinue}>在这里继续</Button>
      ) : (
        !FINAL.includes(end) && <Button onClick={onReturn}>重新加入</Button>
      )}
      {!isGuest && (
        <Link to="/" className={buttonVariants({ variant: 'outline' })}>
          返回首页
        </Link>
      )}
    </Notice>
  )
}
