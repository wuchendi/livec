import { useMutation, useQueryClient } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { Field } from '@/shared/components/field'
import { LoadError } from '@/shared/components/load-error'
import { Button } from '@/shared/components/ui/button'
import { http } from '@/shared/lib/http'
import { ME_KEY } from '@/shared/lib/query-client'
import type { Me } from './me'
import { MeContext, useMeQuery } from './me'

interface Login {
  username: string
  password: string
}

/** Shows the app only after signing in. */
export function LoginGate({ children }: { children: ReactNode }) {
  const me = useMeQuery()
  const client = useQueryClient()
  const signIn = useMutation({
    mutationFn: (login: Login) => http<Me>('POST', '/session', login),
    onSuccess: (user) => {
      // Nothing that another user saw may stay
      client.removeQueries({ predicate: (q) => q.queryKey[0] !== ME_KEY[0] })
      client.setQueryData(ME_KEY, user)
    },
  })
  if (me.data) return <MeContext value={me.data}>{children}</MeContext>
  if (me.data === undefined) {
    return (
      me.error && (
        <LoadError title="打不开网站" error={me.error} onRetry={me.refetch} />
      )
    )
  }
  return (
    <main className="grid min-h-dvh place-items-center p-6">
      <form
        className="w-full max-w-sm space-y-4"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          signIn.mutate({
            username: String(data.get('username')).trim(),
            password: String(data.get('password')),
          })
        }}
      >
        <h1 className="text-center text-xl font-semibold">登录 livec</h1>
        <Field
          id="username"
          label="用户名"
          name="username"
          autoComplete="username"
          required
        />
        <Field
          id="password"
          label="密码"
          name="password"
          type="password"
          autoComplete="current-password"
          required
        />
        <Button type="submit" className="w-full" disabled={signIn.isPending}>
          {signIn.isPending ? '登录中…' : '登录'}
        </Button>
      </form>
    </main>
  )
}
