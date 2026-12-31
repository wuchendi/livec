import {
  BanIcon,
  LockOpenIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from 'lucide-react'
import { ROLE_LABELS, useMe } from '@/features/auth/me'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { LoadError } from '@/shared/components/load-error'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Button } from '@/shared/components/ui/button'
import { formatDate } from '@/shared/lib/format'
import type { User } from './api'
import {
  useBanUserMutation,
  useCreateUserMutation,
  useDeleteUserMutation,
  useUpdateUserMutation,
  useUsersQuery,
} from './api'
import { UserDialog } from './user-dialog'

const COLUMNS: ShellColumn<User>[] = [
  {
    key: 'username',
    header: '用户名',
    width: 'minmax(6rem,1fr)',
    cell: (user) => user.username,
  },
  {
    key: 'role',
    header: '身份',
    width: '7rem',
    core: true,
    cell: (user) =>
      user.is_banned ? (
        <span className="text-destructive">已封禁</span>
      ) : (
        ROLE_LABELS[user.role]
      ),
  },
  {
    key: 'created',
    header: '创建时间',
    width: '11rem',
    cell: (user) => formatDate(user.created_ms),
  },
]

export function UsersPage() {
  const { data: users, error, refetch } = useUsersQuery()
  const create = useCreateUserMutation()
  return (
    <>
      <PageHeader
        title="用户"
        actions={
          <UserDialog
            trigger={
              <Button size="sm">
                <PlusIcon />
                新建用户
              </Button>
            }
            onSubmit={create.mutateAsync}
          />
        }
      />
      {!users && error ? (
        <LoadError title="用户列表加载失败" error={error} onRetry={refetch} />
      ) : (
        <CollectionTable
          label="用户"
          columns={COLUMNS}
          rows={users ?? []}
          loading={!users}
          getRowId={(user) => user.id}
          rowActions={(user) => <UserActions user={user} />}
        />
      )}
    </>
  )
}

function UserActions({ user }: { user: User }) {
  const me = useMe()
  const update = useUpdateUserMutation()
  const remove = useDeleteUserMutation()
  const ban = useBanUserMutation()
  return (
    <>
      <UserDialog
        user={user}
        trigger={
          <IconButton label={`编辑 ${user.username}`} icon={PencilIcon} />
        }
        onSubmit={({ role, password }) =>
          update.mutateAsync({
            id: user.id,
            role: role === user.role ? undefined : role,
            password: password || undefined,
          })
        }
      />
      {user.is_banned ? (
        <IconButton
          label={`解封 ${user.username}`}
          icon={LockOpenIcon}
          onClick={() => ban.mutate({ id: user.id, isBanned: false })}
        />
      ) : (
        <ConfirmDialog
          trigger={
            <IconButton
              label={`封禁 ${user.username}`}
              icon={BanIcon}
              disabled={user.id === me.id}
            />
          }
          title={`封禁用户“${user.username}”？`}
          description="对方会立即退出登录、停止直播、离开连麦和会议，解封之前不能再登录。"
          action="封禁"
          onConfirm={() => ban.mutate({ id: user.id, isBanned: true })}
        />
      )}
      <ConfirmDialog
        trigger={
          <IconButton
            label={`删除 ${user.username}`}
            icon={Trash2Icon}
            disabled={user.id === me.id}
          />
        }
        title={`删除用户“${user.username}”？`}
        description="对方会立即退出登录、停止直播、离开连麦和会议，不能恢复。对方的房间会保留，只有管理员能管理。"
        action="删除"
        onConfirm={() => remove.mutate(user.id)}
      />
    </>
  )
}
