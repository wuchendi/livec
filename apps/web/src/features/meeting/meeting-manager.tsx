import {
  LinkIcon,
  LockIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from 'lucide-react'
import { toast } from 'sonner'
import { useMe } from '@/features/auth/me'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { useShellNavigate } from '@/shared/components/shell/router'
import { Button } from '@/shared/components/ui/button'
import type { MeetingEntry } from './api'
import {
  useCreateMeetingMutation,
  useDeleteMeetingMutation,
  useMeetingsQuery,
  useUpdateMeetingMutation,
} from './api'
import { MeetingDialog } from './meeting-dialog'

const COLUMNS: ShellColumn<MeetingEntry>[] = [
  {
    key: 'name',
    header: '会议',
    width: 'minmax(6rem,1fr)',
    cell: (meeting) => (
      <span className="flex items-center gap-1.5">
        <span className="truncate">{meeting.name}</span>
        {meeting.has_password && (
          <LockIcon
            role="img"
            aria-label="需要密码"
            className="size-3.5 shrink-0 text-muted-foreground"
          />
        )}
      </span>
    ),
  },
  {
    key: 'people',
    header: '会议中',
    width: '4.5rem',
    core: true,
    cell: ({ people }) => (people ? `${people} 人` : '—'),
  },
]
const ADMIN_COLUMNS: ShellColumn<MeetingEntry>[] = [
  ...COLUMNS,
  {
    key: 'creator',
    header: '创建者',
    width: '7rem',
    cell: ({ creator }) => creator ?? '—',
  },
]

/** The list of meetings, for those who may create them. */
export function MeetingManager() {
  const isAdmin = useMe().role === 'admin'
  const { data: meetings, error, refetch } = useMeetingsQuery()
  const create = useCreateMeetingMutation()
  const navigate = useShellNavigate()
  return (
    <>
      <PageHeader
        title="会议"
        actions={
          <MeetingDialog
            trigger={
              <Button size="sm">
                <PlusIcon />
                新建会议
              </Button>
            }
            onSubmit={create.mutateAsync}
          />
        }
      />
      {!meetings && error ? (
        <LoadError title="会议列表加载失败" error={error} onRetry={refetch} />
      ) : (
        <CollectionTable
          label="会议"
          columns={isAdmin ? ADMIN_COLUMNS : COLUMNS}
          rows={meetings ?? []}
          loading={!meetings}
          getRowId={({ id }) => id}
          onOpen={({ id }) => navigate(`/meetings/${id}`)}
          rowActions={(meeting) => <Actions meeting={meeting} />}
          empty={
            <Notice
              title="还没有会议"
              description="新建一个会议，把链接发给别人，就可以一起开会"
            />
          }
        />
      )}
    </>
  )
}

function Actions({ meeting }: { meeting: MeetingEntry }) {
  const { id, name } = meeting
  const update = useUpdateMeetingMutation()
  const remove = useDeleteMeetingMutation()
  const link = `${location.origin}/meetings/${id}`
  return (
    <>
      <IconButton
        label={`复制 ${name} 的链接`}
        icon={LinkIcon}
        onClick={() =>
          navigator.clipboard.writeText(link).then(
            () => toast.success('链接已复制'),
            () => toast.error(`复制失败，请手动复制：${link}`),
          )
        }
      />
      <MeetingDialog
        meeting={meeting}
        trigger={<IconButton label={`编辑 ${name}`} icon={PencilIcon} />}
        onSubmit={(values) => update.mutateAsync({ id, ...values })}
      />
      <ConfirmDialog
        trigger={<IconButton label={`删除 ${name}`} icon={Trash2Icon} />}
        title={`删除“${name}”？`}
        description="链接会失效，正在开会的人会立即断开，不能恢复。"
        action="删除"
        onConfirm={() => remove.mutate(id)}
      />
    </>
  )
}
