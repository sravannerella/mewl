# Mewl acceptance scenarios

## Salesforce account creation and Stripe initiation fee

Generate an API-led Mule application suite that creates a Salesforce Account, retrieves its `AccountNumber`, and charges the Stripe customer associated with the request email a one-time **USD 50.00** initiation fee.

| Application | Responsibility |
| --- | --- |
| Account Onboarding Experience API | Accept the account details and customer email. Return the account number and payment outcome. |
| Account Onboarding Process API | Call Salesforce first. After it returns an account number, call Stripe and pass the account number as payment metadata. |
| Salesforce System API | Create the Account and return its `AccountNumber`. Retrieve it using the created record ID if the create operation returns only that ID. |
| Stripe System API | Resolve the email to a single sandbox customer with a test payment method. Create and confirm a PaymentIntent for `5000` cents in `usd`. |

### Acceptance checks

- Generate and validate each project's `.mewl` file, API contract, and Mule XML. Run the generation preview before writing files.
- Use a Salesforce sandbox Account fixture with `AccountNumber` populated and a Stripe sandbox customer mapped to the test email.
- On success, verify Salesforce creates one account and Stripe records one confirmed payment for USD 50.00. The returned account number and the Stripe payment metadata must match the Salesforce `AccountNumber`.
- When Salesforce fails or returns no account number, verify that Stripe receives no payment request.
- When Stripe declines the payment, verify that the process reports payment failure and retains the created account number for reconciliation.
- Replay the same onboarding request and verify that it creates neither a second account nor a second payment. Use one stable onboarding request ID for deduplication and the Stripe idempotency key.
