import { useMutation } from '@tanstack/react-query'
import { LogOutIcon } from 'lucide-react'
import type { ComponentProps } from 'react'
import { useRef, useState } from 'react'
import { useMe } from '@/features/auth/me'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from '@/shared/components/ui/alert-dialog'
import { Button } from '@/shared/components/ui/button'
import { http } from '@/shared/lib/http'
import type { Session } from './api'
import { ButtonText } from './own-controls'
import type { Visit } from './visit'

interface Props {
  meetingId: string
  visit: Visit
}

/** Leaves at once, or asks the host what happens to the meeting. */
export function LeaveButton({ meetingId, visit }: Props) {
  const me = useMe()
  const { room, session } = visit
  // Without a connection the stay may be over, and with it the role
  if (room && session?.host_id === me.id)
    return (
      <HostLeaveButton
        meetingId={meetingId}
        visit={visit}
        others={session.people.filter(({ id }) => id !== me.id)}
      />
    )
  return <Trigger onClick={visit.leave} />
}

const Trigger = (props: ComponentProps<typeof Button>) => (
  <Button variant="destructive" {...props}>
    <LogOutIcon />
    <ButtonText>离开</ButtonText>
  </Button>
)

const LINK_STAYS = '链接仍然有效，之后可以再开会。'

function HostLeaveButton({
  meetingId,
  visit,
  others,
}: Props & { others: Session['people'] }) {
  const [isOpen, setIsOpen] = useState(false)
  const first = useRef<HTMLButtonElement>(null)
  const end = useMutation({
    mutationFn: () => http('DELETE', `/meetings/${meetingId}/session`),
    onSettled: visit.read,
  })
  // The service chooses the same person
  const next = others.find(({ is_guest }) => !is_guest) ?? others[0]
  const isEndFirst = !next || next.is_guest
  const leaveText = !next
    ? '仅离开'
    : next.is_guest
      ? '离开，让他们继续'
      : '离开'
  const choices = [
    {
      text: next ? '结束所有人的会议' : '结束会议',
      act: () => {
        setIsOpen(false)
        end.mutate()
      },
    },
    { text: leaveText, act: visit.leave },
  ]
  if (isEndFirst) choices.reverse()
  return (
    <AlertDialog open={isOpen} onOpenChange={setIsOpen}>
      <AlertDialogTrigger render={<Trigger disabled={end.isPending} />} />
      <AlertDialogContent initialFocus={first}>
        <AlertDialogHeader>
          <AlertDialogTitle>
            {next
              ? `离开后，${next.name} 会成为主持人`
              : '会议里没有其他人了，要结束会议吗？'}
          </AlertDialogTitle>
          <AlertDialogDescription>
            {next
              ? `也可以结束会议，所有人都会断开。${LINK_STAYS}`
              : `仅离开的话，5 分钟内可以回来。${LINK_STAYS}`}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter className="sm:flex-wrap">
          <AlertDialogCancel>取消</AlertDialogCancel>
          {choices.map(({ text, act }, index) => (
            <AlertDialogAction
              key={text}
              ref={index === 1 ? first : undefined}
              variant={index === 1 ? 'destructive' : 'outline'}
              onClick={act}
            >
              {text}
            </AlertDialogAction>
          ))}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
