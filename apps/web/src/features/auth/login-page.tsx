import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Link, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'
import { Field } from '@/shared/components/field'
import { ModeToggle } from '@/shared/components/mode-toggle'
import { Button, buttonVariants } from '@/shared/components/ui/button'
import { http } from '@/shared/lib/http'
import { ME_KEY } from '@/shared/lib/query-client'
import { cn } from '@/shared/lib/utils'
import type { Me } from './me'
import { useMeOrGuest } from './me'

interface Login {
  username: string
  password: string
}

/** Whether a page is open to guests. */
const isGuestPath = (path: string) => /^\/rooms\/[^/?#]+$/.test(path)

interface Props {
  /** Path of the page to show afterwards. */
  from: string
}

export function LoginPage({ from }: Props) {
  const isSignedIn = useMeOrGuest() !== null
  const { history } = useRouter()
  const client = useQueryClient()
  const signIn = useMutation({
    mutationFn: (login: Login) => http<Me>('POST', '/session', login),
    onSuccess: (user) => {
      // Nothing that another user saw may stay
      client.removeQueries({ predicate: (q) => q.queryKey[0] !== ME_KEY[0] })
      client.setQueryData(ME_KEY, user)
    },
  })
  useEffect(() => {
    if (isSignedIn) history.replace(from)
  }, [isSignedIn, history, from])
  if (isSignedIn) return null
  return (
    <main className="grid min-h-dvh place-items-center p-6">
      <div className="fixed top-3 right-4">
        <ModeToggle />
      </div>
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
        {isGuestPath(from) && (
          <Link
            to={from}
            className={cn(buttonVariants({ variant: 'ghost' }), 'w-full')}
          >
            返回直播
          </Link>
        )}
      </form>
    </main>
  )
}
