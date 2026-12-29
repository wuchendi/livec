import { useMutation } from '@tanstack/react-query'
import { toast } from 'sonner'
import { Field } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { http } from '@/shared/lib/http'
import { NewPasswordField } from './password-field'

interface Props {
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
}

/** Changes the own password. */
export function PasswordDialog(props: Props) {
  const change = useMutation({
    mutationFn: (passwords: { current: string; new: string }) =>
      http('PUT', '/me/password', passwords),
    onSuccess: () => toast.success('密码已修改，其他设备需要重新登录'),
  })
  return (
    <FormDialog
      {...props}
      title="修改密码"
      action="保存"
      onSubmit={(data) =>
        change.mutateAsync({
          current: String(data.get('current')),
          new: String(data.get('new')),
        })
      }
    >
      <Field
        id="current-password"
        label="当前密码"
        name="current"
        type="password"
        autoComplete="current-password"
        required
      />
      <NewPasswordField id="new-password" label="新密码" name="new" required />
    </FormDialog>
  )
}
