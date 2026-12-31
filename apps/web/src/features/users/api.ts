import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type { AccountRole, Me } from '@/features/auth/me'
import { http } from '@/shared/lib/http'

export interface User extends Me {
  role: AccountRole
  created_ms: number
  is_banned: boolean
}

export const useUsersQuery = () =>
  useQuery({
    queryKey: ['users'],
    queryFn: () => http<User[]>('GET', '/users'),
  })

function useUserMutation<Input>(
  mutationFn: (input: Input) => Promise<unknown>,
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn,
    onSettled: () => client.invalidateQueries({ queryKey: ['users'] }),
  })
}

export const useCreateUserMutation = () =>
  useUserMutation(
    (user: { username: string; password: string; role: AccountRole }) =>
      http('POST', '/users', user),
  )
export const useUpdateUserMutation = () =>
  useUserMutation(
    ({
      id,
      ...change
    }: {
      id: string
      role?: AccountRole
      password?: string
    }) => http('PATCH', `/users/${id}`, change),
  )
export const useBanUserMutation = () =>
  useUserMutation(({ id, isBanned }: { id: string; isBanned: boolean }) =>
    http(isBanned ? 'PUT' : 'DELETE', `/users/${id}/ban`),
  )
export const useDeleteUserMutation = () =>
  useUserMutation((id: string) => http('DELETE', `/users/${id}`))
