import { EyeIcon, EyeOffIcon } from 'lucide-react'
import type { ComponentProps } from 'react'
import { useState } from 'react'
import { cn } from '@/shared/lib/utils'
import { Button } from './button'
import { Input } from './input'

/** An input with a button that shows or hides the password. */
export function PasswordInput({
  className,
  ...props
}: ComponentProps<typeof Input>) {
  const [isShown, setIsShown] = useState(false)
  return (
    <div className="relative">
      <Input
        {...props}
        type={isShown ? 'text' : 'password'}
        // Edge has a button of its own
        className={cn('pr-10 [&::-ms-reveal]:hidden', className)}
      />
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={isShown ? '隐藏密码' : '显示密码'}
        className="absolute inset-y-0 right-1 my-auto text-muted-foreground"
        onClick={() => setIsShown(!isShown)}
      >
        {isShown ? <EyeOffIcon /> : <EyeIcon />}
      </Button>
    </div>
  )
}
