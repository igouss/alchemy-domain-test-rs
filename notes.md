the rule checker will test many command sequences but won't mathematically prove rules.
>
**Rust port checks rules, does not prove them**
 The original package tests a domain model in two ways:
* **Story**: given these events, when this command, then these events. This is being ported closely, including replaying every order of concurrent work.
* **Verify**: states rules that must always hold. The original *proves* them with a solver (z3) by reading the TypeScript source.
The main agent decided, without asking, that the Rust version of Verify will only **try all short command sequences plus random walks**. A passing rule means "no tested
sequence broke it", not "proved for every input".
Also left out: queries, projections and streams, rewrites, compactions, multi-aggregate decisions, and sealed data.
