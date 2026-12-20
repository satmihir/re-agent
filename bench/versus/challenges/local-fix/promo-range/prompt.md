A customer placing an order at exactly the start of a campaign didn't receive its discount. For example, a campaign starting at `2026-04-01T00:00:00Z` is rejected at that exact instant, although it works one second later. The check is in `src/promotions.js`.

Campaign windows include their start instant and exclude their end instant. Please fix the eligibility check so cart quotes honor that window.
