import { client } from './client'

export async function getUserById(id: string) {
  return fetch(`/users/${id}`).then((r) => r.json())
}

export function createUser(email: string) {
  return fetch('/users', { method: 'POST', body: JSON.stringify({ email }) })
}

export function loadUser(id: string) {
  return client.userService.getUser({ id })
}

export function pageOfUsers(page: number) {
  return client.userService.listUsers({ page })
}
