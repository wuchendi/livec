import { Link, useLocation } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { buttonVariants } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'

interface Props {
  className?: string
  children: ReactNode
}

/** Opens the sign-in, which leads back to the current page. */
export function SignInLink({ className, children }: Props) {
  const from = useLocation({ select: ({ href }) => href })
  return (
    <Link
      to="/login"
      search={{ from }}
      className={cn(
        buttonVariants({ variant: 'outline', size: 'sm' }),
        className,
      )}
    >
      {children}
    </Link>
  )
}
