export const listOrders = () => fetch('/orders')
export const cancelOrder = (id: string) => fetch(`/orders/${id}`, { method: 'DELETE' })
export const stats = () => fetch('/admin/stats')
