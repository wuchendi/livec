import {
  PencilIcon,
  PlusIcon,
  PowerIcon,
  PowerOffIcon,
  SendIcon,
  Trash2Icon,
} from 'lucide-react'
import { toast } from 'sonner'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button } from '@/shared/components/ui/button'
import type { Channel } from './api'
import {
  deliveryText,
  KIND_LABELS,
  targetText,
  useChannelsQuery,
  useDeleteChannelMutation,
  useSaveChannelMutation,
  useTestChannelMutation,
} from './api'
import { ChannelDialog } from './channel-dialog'
import { Deliveries } from './deliveries'
import { EVENT_LABELS, EVENTS } from './events'

const COLUMNS: ShellColumn<Channel>[] = [
  {
    key: 'target',
    header: '接收方',
    width: 'minmax(7rem,1fr)',
    cell: targetText,
  },
  {
    key: 'kind',
    header: '类型',
    width: '6rem',
    cell: ({ kind }) => KIND_LABELS[kind],
  },
  {
    key: 'events',
    header: '事件',
    width: 'minmax(8rem,1fr)',
    cell: ({ events }) =>
      events.length === EVENTS.length
        ? '全部事件'
        : events.map((event) => EVENT_LABELS[event]).join('、'),
  },
  {
    key: 'status',
    header: '状态',
    width: '5rem',
    core: true,
    cell: ({ is_active }) =>
      is_active ? (
        '已启用'
      ) : (
        <span className="text-muted-foreground">已停用</span>
      ),
  },
]

export function NotificationsPage() {
  const { data: channels, error, refetch } = useChannelsQuery()
  return (
    <>
      <PageHeader
        title="通知"
        actions={
          <ChannelDialog
            trigger={
              <Button size="sm">
                <PlusIcon />
                新建通知
              </Button>
            }
          />
        }
      />
      {!channels && error ? (
        <LoadError title="通知加载失败" error={error} onRetry={refetch} />
      ) : (
        <CollectionTable
          label="通知"
          columns={COLUMNS}
          rows={channels ?? []}
          loading={!channels}
          getRowId={(channel) => channel.id}
          rowActions={(channel) => <ChannelActions channel={channel} />}
          actionsWidth="7rem"
          empty={
            <Notice
              title="还没有通知"
              description="直播、回放或系统告警有变化时，可以发到 Webhook、Telegram 或浏览器。"
            />
          }
        />
      )}
      <Deliveries />
    </>
  )
}

function ChannelActions({ channel }: { channel: Channel }) {
  const save = useSaveChannelMutation()
  const remove = useDeleteChannelMutation()
  const test = useTestChannelMutation()
  const { id, is_active } = channel
  const name = targetText(channel)
  return (
    <>
      <IconButton
        label={`测试 ${name}`}
        icon={SendIcon}
        disabled={test.isPending}
        onClick={() =>
          test.mutate(id, {
            onSuccess: (delivery) => {
              if (delivery.error)
                toast.error(`测试通知没有送达：${deliveryText(delivery)}`)
              else toast.success('测试通知已送达')
            },
          })
        }
      />
      <ChannelDialog
        channel={channel}
        trigger={<IconButton label={`编辑 ${name}`} icon={PencilIcon} />}
      />
      <IconButton
        label={`${is_active ? '停用' : '启用'} ${name}`}
        icon={is_active ? PowerOffIcon : PowerIcon}
        disabled={save.isPending}
        onClick={() => save.mutate({ id, is_active: !is_active })}
      />
      <ConfirmDialog
        trigger={<IconButton label={`删除 ${name}`} icon={Trash2Icon} />}
        title={`删除通知“${name}”？`}
        description="以后的事件不再发到这里，不能恢复。已有的消息记录会保留 30 天。"
        action="删除"
        onConfirm={() => remove.mutate(id)}
      />
    </>
  )
}
