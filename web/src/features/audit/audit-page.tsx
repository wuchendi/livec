import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import type { Role } from '@/features/auth/me'
import { ROLE_LABELS } from '@/features/auth/me'
import { MODE_LABELS } from '@/features/rooms/room-table'
import { Notice } from '@/shared/components/notice'
import { Button } from '@/shared/components/ui/button'
import { explain } from '@/shared/lib/explain'
import { http } from '@/shared/lib/http'
import { CollectionPager } from '@/shell/collection/collection-pager'
import { CollectionTable } from '@/shell/collection/collection-table'
import type { ShellColumn } from '@/shell/collection/columns'
import { PageBody } from '@/shell/layout/page-body'
import { PageHeader } from '@/shell/layout/page-header'

interface Entry {
  id: number
  at_ms: number
  actor: string
  action: string
  room: string | null
  detail: {
    name?: string | null
    mode?: keyof typeof MODE_LABELS | null
    guest?: string
    status?: string
    user?: string
    text?: string
    role?: Role | null
    is_password_reset?: boolean
  } | null
}

/** Entries on one page; fixed by the service. */
const PAGE_SIZE = 20

const ACTIONS: Record<string, string> = {
  'session.create': '登录',
  'room.create': '新建房间',
  'room.update': '修改房间',
  'room.delete': '删除房间',
  'key.reset': '重置推流码',
  'broadcast.start': '开始直播',
  'broadcast.end': '结束直播',
  'whip.issue': '用浏览器推流',
  'stage.join': '主播上台',
  'guest.accept': '同意上台',
  'guest.mute': '静音嘉宾',
  'guest.dismiss': '请嘉宾下台',
  'message.delete': '删除消息',
  'chat.mute': '禁言',
  'chat.unmute': '解除禁言',
  'user.create': '新建用户',
  'user.update': '修改用户',
  'user.ban': '封禁用户',
  'user.unban': '解封用户',
  'user.delete': '删除用户',
  'user.change_password': '修改自己的密码',
}

const actionText = ({ action, detail }: Entry) =>
  detail?.status === 'rejected' ? '拒绝上台' : (ACTIONS[action] ?? action)

const detailText = ({ detail }: Entry) =>
  [
    detail?.user && `用户：${detail.user}`,
    detail?.text && `消息：${detail.text}`,
    detail?.role && `身份：${ROLE_LABELS[detail.role]}`,
    detail?.is_password_reset && '重置了密码',
    detail?.guest && `嘉宾：${detail.guest}`,
    detail?.name && `名称：${detail.name}`,
    detail?.mode && `模式：${MODE_LABELS[detail.mode]}`,
  ]
    .filter(Boolean)
    .join('，') || '—'

const COLUMNS: ShellColumn<Entry>[] = [
  {
    key: 'time',
    header: '时间',
    width: '11rem',
    cell: ({ at_ms }) =>
      new Date(at_ms).toLocaleString('zh-CN', { hour12: false }),
  },
  { key: 'actor', header: '操作人', width: '6rem', cell: (e) => e.actor },
  {
    key: 'action',
    header: '操作',
    width: '8rem',
    core: true,
    cell: actionText,
  },
  {
    key: 'room',
    header: '房间',
    width: 'minmax(6rem,1fr)',
    cell: (e) => e.room ?? '—',
  },
  {
    key: 'detail',
    header: '详情',
    width: 'minmax(8rem,1fr)',
    cell: detailText,
  },
]

export function AuditPage() {
  const [page, setPage] = useState(1)
  const { data, error, refetch } = useQuery({
    queryKey: ['audit', page],
    queryFn: () =>
      http<{ items: Entry[]; total: number }>('GET', `/audit?page=${page}`),
    placeholderData: keepPreviousData,
  })
  return (
    <>
      <PageHeader title="操作记录" />
      <PageBody fill>
        {!data && error ? (
          <Notice title="操作记录加载失败" description={explain(error)}>
            <Button variant="outline" onClick={() => refetch()}>
              重试
            </Button>
          </Notice>
        ) : (
          <>
            <CollectionTable
              label="操作记录"
              columns={COLUMNS}
              rows={data?.items ?? []}
              loading={!data}
              getRowId={(entry) => String(entry.id)}
              empty={
                <Notice
                  title="还没有操作记录"
                  description="登录、管理房间和直播时的操作会显示在这里。"
                />
              }
            />
            <CollectionPager
              page={page}
              pageSize={PAGE_SIZE}
              total={data?.total ?? 0}
              onPageChange={setPage}
            />
          </>
        )}
      </PageBody>
    </>
  )
}
