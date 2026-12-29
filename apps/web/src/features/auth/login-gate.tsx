import { Navigate, useLocation } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { MeContext, useMeQuery } from './me'

interface Props {
  children: ReactNode
  /** What the current page shows without signing in, if anything. */
  guestPage?: ReactNode
}

/** Leads to the sign-in, except from the pages for guests. */
export function LoginGate({ children, guestPage }: Props) {
  const me = useMeQuery()
  if (me.data) return <MeContext value={me.data}>{children}</MeContext>
  if (me.data === undefined) {
    return (
      me.error && (
        <LoadError title="打不开网站" error={me.error} onRetry={me.refetch} />
      )
    )
  }
  return guestPage || <ToLogin />
}

function ToLogin() {
  const href = useLocation({ select: (location) => location.href })
  // The address changes before this page is gone
  const [from] = useState(href)
  return <Navigate to="/login" search={from === '/' ? {} : { from }} replace />
}
