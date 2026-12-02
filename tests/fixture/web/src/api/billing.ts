import { gql } from '@apollo/client'

export const INVOICES = gql`
  query Invoices {
    invoices(first: 10) { id total }
  }
`
export const LAST_LOGIN = gql`
  query Me { user(id: "me") { lastLogin } }
`
