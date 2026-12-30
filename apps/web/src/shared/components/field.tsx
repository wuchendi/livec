import type { ComponentProps } from 'react'
import { Input } from './ui/input'
import { Label } from './ui/label'
import { PasswordInput } from './ui/password-input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from './ui/select'

interface FieldProps extends ComponentProps<typeof Input> {
  id: string
  label: string
  hint?: string | undefined
}

export const Field = ({ label, hint, ...input }: FieldProps) => (
  <div className="space-y-2">
    <Label htmlFor={input.id}>{label}</Label>
    {input.type === 'password' ? (
      <PasswordInput {...input} />
    ) : (
      <Input {...input} />
    )}
    {hint && <p className="text-sm text-muted-foreground">{hint}</p>}
  </div>
)

interface SelectFieldProps<Value extends string> {
  id: string
  label: string
  /** Texts by value, in the order of the menu; only those that can be chosen. */
  options: Partial<Record<Value, string>>
  value: Value
  onChange: (value: Value) => void
  isDisabled: boolean
  hint?: string | undefined
}

export function SelectField<Value extends string>({
  id,
  label,
  options,
  value,
  onChange,
  isDisabled,
  hint,
}: SelectFieldProps<Value>) {
  const items = (Object.keys(options) as Value[]).map((value) => ({
    value,
    label: options[value],
  }))
  return (
    <div className="space-y-2">
      <Label htmlFor={id}>{label}</Label>
      <Select
        id={id}
        items={items}
        value={value}
        onValueChange={(value) => value && onChange(value)}
        disabled={isDisabled}
      >
        <SelectTrigger className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {items.map((item) => (
            <SelectItem key={item.value} value={item.value}>
              {item.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {hint && <p className="text-sm text-muted-foreground">{hint}</p>}
    </div>
  )
}
