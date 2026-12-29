import { useMutation, useQueryClient } from '@tanstack/react-query'
import { KeyRoundIcon, LogOutIcon } from 'lucide-react'
import { useState } from 'react'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/shared/components/ui/dropdown-menu'
import { http } from '@/shared/lib/http'
import { ME_KEY } from '@/shared/lib/query-client'
import { ROLE_LABELS, useMe } from './me'
import { PasswordDialog } from './password-dialog'

export function UserMenu() {
  const me = useMe()
  const client = useQueryClient()
  const [isChangingPassword, setIsChangingPassword] = useState(false)
  const signOut = useMutation({
    mutationFn: () => http('DELETE', '/session'),
    onSuccess: () => client.setQueryData(ME_KEY, null),
  })
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="我的账号"
          className="grid size-7 place-items-center rounded-full bg-foreground/10 text-xs font-medium uppercase outline-none hover:bg-foreground/15 focus-visible:ring-2 focus-visible:ring-ring"
        >
          {me.username.slice(0, 1)}
        </DropdownMenuTrigger>
        <DropdownMenuContent side="right" align="end" className="w-44">
          <DropdownMenuGroup>
            <DropdownMenuLabel>
              {me.username}（{ROLE_LABELS[me.role]}）
            </DropdownMenuLabel>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => setIsChangingPassword(true)}>
            <KeyRoundIcon />
            修改密码
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => signOut.mutate()}>
            <LogOutIcon />
            退出登录
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <PasswordDialog
        isOpen={isChangingPassword}
        onOpenChange={setIsChangingPassword}
      />
    </>
  )
}
