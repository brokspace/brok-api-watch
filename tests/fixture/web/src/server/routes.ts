// The web app's own server routes.
app.get('/health', (_req, res) => res.send('ok'))
app.get('/orders', ordersPage)
