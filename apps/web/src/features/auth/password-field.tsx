import { Field } from '@/shared/components/field'

interface Props {
  id: string
  name: string
  label: string
  placeholder?: string
  required: boolean
}

/** For a new password. The service also refuses common ones. */
export const NewPasswordField = ({
  placeholder = '至少 10 个字符',
  ...field
}: Props) => (
  <Field
    {...field}
    placeholder={placeholder}
    type="password"
    autoComplete="new-password"
    minLength={10}
    maxLength={100}
  />
)
