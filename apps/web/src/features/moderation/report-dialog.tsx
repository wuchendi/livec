import { FlagIcon } from 'lucide-react'
import type { ReactElement } from 'react'
import { useState } from 'react'
import { toast } from 'sonner'
import { FormDialog } from '@/shared/components/form-dialog'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { Label } from '@/shared/components/ui/label'
import { Textarea } from '@/shared/components/ui/textarea'
import type { Target } from './api'
import { useReportMutation } from './api'

interface Props {
  /** Address of the room or meeting. */
  path: string
  target: Target
  /** What it is called when the target is the place itself. */
  place?: string
  trigger?: ReactElement
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
}

/** Asks for the reason of a report. */
export function ReportDialog({ path, target, place, ...dialog }: Props) {
  const report = useReportMutation(path)
  const object = target.message ? '消息' : target.user ? '用户' : place
  return (
    <FormDialog
      {...dialog}
      title={`举报${object}`}
      action="提交举报"
      onSubmit={async (data) => {
        const reason = String(data.get('reason')).trim()
        await report.mutateAsync({ ...target, reason })
        toast.success('举报已提交，管理员会处理')
      }}
    >
      <div className="space-y-2">
        <Label htmlFor="report-reason">举报原因</Label>
        <Textarea
          id="report-reason"
          name="reason"
          maxLength={200}
          placeholder="请说明有什么问题"
          required
        />
      </div>
    </FormDialog>
  )
}

/** The button on the page of a room or meeting. */
export function ReportPlace({ path, place }: { path: string; place: string }) {
  const [isOpen, setIsOpen] = useState(false)
  return (
    <ReportDialog
      path={path}
      target={{}}
      place={place}
      trigger={<IconButton label={`举报${place}`} icon={FlagIcon} />}
      isOpen={isOpen}
      onOpenChange={setIsOpen}
    />
  )
}
