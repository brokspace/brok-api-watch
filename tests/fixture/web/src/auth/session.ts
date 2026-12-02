// A local helper that has nothing to do with the API.
export function getUser() {
  return JSON.parse(localStorage.getItem('user') ?? 'null')
}
const invoices = [] as string[]
export const remember = () => invoices.length
