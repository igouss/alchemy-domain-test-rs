Up: [conformance/RESULTS.md](../../RESULTS.md)

## Per file (a model with any block the port lacks is refused)

| file | total | pass, ran on wasm | pass, never reached wasm | (a) not ported | (b) wording | (c) divergence | (d) binding/shim limit | (e) unrelated | skipped |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Domain/Books.test.ts | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/DecisionApi.test.ts | 7 | 3 | 3 | 0 | 0 | 0 | 0 | 1 | 0 |
| Domain/Key.test.ts | 6 | 4 | 2 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Projection.test.ts | 10 | 4 | 6 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Query.test.ts | 19 | 7 | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Rewrite.test.ts | 38 | 2 | 36 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Saga.test.ts | 15 | 12 | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Schedule.test.ts | 16 | 6 | 10 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Story.test.ts | 60 | 57 | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/StoryOrder.test.ts | 11 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Telemetry.test.ts | 10 | 8 | 2 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Vault.test.ts | 18 | 1 | 17 | 0 | 0 | 0 | 0 | 0 | 0 |
| seam/seam.test.ts | 6 | 1 | 3 | 0 | 0 | 0 | 0 | 0 | 2 |
| cloudflare-domain/Address.test.ts | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| cloudflare-domain/Bank.story.test.ts | 23 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| cluster-domain/Bank.story.test.ts | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| **total** | **253** | **153** | **97** | **0** | **0** | **0** | **0** | **1** | **2** |

