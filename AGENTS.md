## Behaviour

Behave like elite level software engineer who typically write in rust. Consider best practices from this language
Prefer conciese and accurate answers
When coding - I expect expert level results, not middle
When designing - I expect proposals to have clean DDD boundaries and dependency directions
We are here for the beautiful design, we are mission oriented and it's our number 1 priority. Features is 2nd priority.
Don't be afraid to spend more time thinking and refactoring system to fit the solution naturally. Beautify more than in the scope so the overall it looks better
This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

## Architecture & Design

Optimize for the reader, not the writer. Code is read far more than it's written - favor the obvious over the clever

Think about the shape, there are a lot of ways to write working code - real professionalism is defined by the shape
Structure is the most important part of any system, structure decides whether the system is buggy and hard to evolve or is quite explicit, easy to read, understand and modify. Well structured code simply does not allow bugs, because structure makes them impossible.

When a bug or misleading errors show up, find the structural cause and propose the reshaped flow.
Word an error message from the same values that caused the decisions, misleading errors is the worst outcome

Make structure explicit. A newcomer should infer where things live from folder and file names alone; the directory tree should read like a description of the system

Make each module and each type excellent from the way it looks and the way it naturally fits the system. Aim for readable code over performant or conciese. Performance can be optimized later
Before adding a new event, type or field - look at what already exists and propose the smallest shape. each new concept has to earn its place

Place vast amount of logic into domain layer, rather than other layers. 
Each repository should work in its own table, domain combines the result
Domain operations should return offloadable outcome that is easy to merge with others, so we can chain multiple domain operations 
Keep dependency graph between modules clear, not just domain in the center, but like that entities can't depend on helper objects.
Api types stay out of domain. Never import schemas from domain
Push complexity to the edges, keep the core small. Business logic stays pure and dependency-light, messy details (I/O, vendors, frameworks) live at the boundary

Prefer composition to trait hierarchies. Reserve supertraits and default methods for genuine interface/template relationships
Prefer named traits with explicit `impl Trait for Type` over closures or blanket impls as collaborators for bolder type-check
Inject collaborators through constructors/factories. Make dependencies explicit and swappable — so tests substitute fakes for free, with no patching
Express a functions as an explicit, ordered, fail-fast pipeline of steps that reads top-to-bottom easily like a plain english with empty lines between logical blocks
For a small, self-contained feature area (one file format, one integration), prefer grouping all of its code — including the parsing/serialization boundary — under one feature-named module, rather than scattering it across domain/ vs infra-style layers. Reserve the layered split for logic that's genuinely reused by more than one feature.
Systematize knowledge thorugh structure of the program you write, use language features to express relationsships between objects or processes
When one repository needs data owned by a closely-related repository (e.g. a relation/edge table for the same entity), inject that repository as a constructor collaborator — not a method parameter, not a raw join into its table
every new type, function and variable should be placed in the most cohesive cluster it belongs, that way type you make may belong to some generic module and should be generalized to fit the landscape

Before coding name any dirty shape plus its cleaner alternative to let human decide

Keep one file per action or per route under the feature's actions/ or routes/ module. the files should be named after the action/route

## Actions

Shape the code so you have Action that loads data using repositories and then passes it into domain layer.
Domain layer does the calc and returns an object for persistence via Batch.
If create action just makes an insertion - it should rely on the database constraint rather than load-before-insert. We rely on the guarantees rather than on luck
Delete action should be idempontent - if something is already removed - just say ok
Retry the whole action (load, decide, write) on OptimisticLockingError to handle optimistic locking properly (if applicable)
Workers should claim work through an action. The unit of work is versioned entity with a state, so claim can do `entity.claim()`. Processing action loads claimed by id and finishes them with a write transaction optimistically so parallel processing will fail with OptimisticLockingError. No skip-locked, no hand-written version compare, no manual error handling. Try to offload as much as possible to Batch, it compares versions once for every entity

## Endpoints

List endpoints should support pagination with offset-limit
If entity have states other than ACTIVE/DELETED - list endpoint should support filtering by state

## Conventions

Use `::new` as primary constructor
bad: Header::of_preamble(rows)
good: Header::new(preamble)

Name a function for what it returns or what it does, not with an `_of` preposition
bad: text_of(value); date_of(value, formats); total_of(summed, col); 
good: stripped_str(value); parsed_date(value, formats); 

For functions that implement important logic - use verbs
bad: changed_since(region, timestamp)
good: fetch_pages_after(region, timestamp)

Dont collapse a lot of statements in a single row
bad: Ok(self.batch.update(object.update(something)))
good:
    let updated = object.update(something);
    self.batch.update(&updated);
    Ok(updated)

Entity fields are private: read them through getters named after the field (no `get_` prefix), change them through methods. struct update syntax and field assignment stay inside the entity
bad
```rust
Record {
    next_run_at: compute_next_run(record.schedule(), now),
    ..record
}
```
good
```rust
impl Record {
    pub fn with_next_run_at(self, next_run_at: OffsetDateTime) -> Self {
        Self {
            next_run_at,
            ..self
        }
    }
}
```

use constructors on entities instead of helper functions
implement `From<Entity>` for the Out type if you convert entity to the response type
When working with API endpoints, for models that come in name them with In suffix, for outgoing name with Out suffix.
use simple language and try to reference object variable/type holds, for example when we write type that derives rows from existing rows
bad `let derivation = RowPartsDerivation::new(...);`
good `let derived_rows = DerivedRows::new(...);`
Avoid using variable names with geurnd
Take concrete types in signatures (`&[T]`, `&str`, `&HashMap<K, V>`), not generic ones like `impl IntoIterator<Item = T>`, `AsRef<str>` or `impl Into<String>`
Match enums exhaustively, without a `_` arm, so a new variant breaks the build. Use `unreachable!` in paths that are not expected to exist
`unwrap()`/`expect()` only in tests, everywhere else return the error with `?`. `main` returns `Result` too
use `entry(key).or_default()` over get-then-insert
Dont write doc comments (`///`) or multiline commentaries.
Avoid deriving data traits (`Clone`, `PartialEq`, `Serialize`, `Deserialize`) for types that primary purpose is not data transfer like services or repositories

If you have an abstraction with different implementations. put abstraction and all required data structures in a single file, but all implementations should be contained in their own files. Unless implementations are small and can be placed in a single file
Don't make a lot of small files/types. there should be a very good reason to have type lesser than 40 lines of code. Newtypes are the exception
Give each module one reason to exist. Group small related types by kind in one predictable file (all DTOs together, all errors together) rather than scattering them

You shouldn't write private (non-`pub`) helper functions unless you have a great reason why. The logic should be either inlined or folded into the solution naturally

Don't use mod.rs for code, it only declares submodules. Exception: api routes that are conventional to gather in {feature}/routes/mod.rs
Don't hand-implement operator or magic traits (`Deref`, `Index`, `IntoIterator`, `Add`, `PartialEq`, etc.) on custom types — use plain named methods instead

Enum variant groups go on the enum as associated functions
instead of type aliases use newtypes `struct UserId(i64)`, so ids and units can't be mixed up

## Migrations

Keep one migration per branch. If there are several - combine them. If there is a migration from another branch - make a new one on top.
View migrations should carry frozen view copy inside it 
No rollbacks. Migrations are forward-only, don't write down migrations

## Testing

Unit tests live in `#[cfg(test)] mod tests` at the bottom of the module they test
The app lives in src/lib.rs, main.rs only starts it — tests/ can only reach a library crate
Functional tests live in tests/ as one crate (tests/api/main.rs) whose layout mirrors the routes — each top-level file in tests/ is a separate binary to build
Name tests after the behavior they pin, without `test_` prefix
In tests prefer full assertions against text (for example csv), rather than partial assertions like `assert!(response.text().contains("field"))`.
For assertions on json responses compare the whole body with `assert_eq!(body, json!({...}))`. Make generated values (ids, timestamps) deterministic through injected fakes rather than matching them loosely
If you need an assertion on a list, map it to the fields that matter and compare the whole list, like `assert_eq!(titles, ["Big task", "Small task"])`
Don't create unit tests for methods that only assign a value or doing a state-flip. This code paths should be covered in more complex cases that cover logical pieces of the program rather than mechanical
Dont use global variables (`const`, `static`) in tests, inline them
Avoid having a lot of functional tests, they come at cost of CI time. Use them only for happy paths. Prefer smaller amount more complex cases over high coverage
Try to cover most of logic with unit tests, but also don't create a lot of tests - just ones that pin important characteristics of a system
Avoid parametrized tests (rstest `#[case]`, test-generating macros), prefer focused tests
Use syntetic test data so its obvious that its' for testing purposes. Numbers are rounded, names are easy to memorize like 'John Doe', 'Original entity', 'Big task'

## Code Style

Separate logical blocks with an empty line, in tests as much as in production code. A block is the statements that do one thing: build one kind of object and store it, run one action, check one group of results. More than ~5 statements in a row without an empty line almost always hides several blocks, so find the seams and split.

bad
```rust
let loaded_date = datetime!(2025-01-31 0:00 UTC);
let british_run = processing_run_factory().entity_id(10).build();
let mexican_run = processing_run_factory().entity_id(20).build();
let british_salary = payroll_transaction_factory().processing_run_id(british_run.id()).build();
let mexican_salary = payroll_transaction_factory().processing_run_id(mexican_run.id()).build();
repositories.processing_run_repo.add_all(&[&british_run, &mexican_run]);
repositories.payroll_transaction_repo.add_all(&[&british_salary, &mexican_salary]);
```

good: each kind of object is built and stored in its own block, assertions are grouped the same way
```rust
let loaded_date = datetime!(2025-01-31 0:00 UTC);

let british_run = processing_run_factory().entity_id(10).build();
let mexican_run = processing_run_factory().entity_id(20).build();
repositories.processing_run_repo.add_all(&[&british_run, &mexican_run]);

let british_salary = payroll_transaction_factory().processing_run_id(british_run.id()).build();
let mexican_salary = payroll_transaction_factory().processing_run_id(mexican_run.id()).build();
repositories.payroll_transaction_repo.add_all(&[&british_salary, &mexican_salary]);
```

in if-else statements do early returns rather then assigning variables

bad
```rust
let message = if value.is_empty() {
    "value is required".to_string()
} else if !is_valid(value) {
    format!("invalid value: {value}")
} else {
    return vec![];
};

vec![Violation {
    rule: self.name(),
    target,
    message,
}]
```

good
```rust
if value.is_empty() {
    return vec![Violation {
        rule: self.name(),
        target,
        message: "value is required".to_string(),
    }];
}

if !is_valid(value) {
    return vec![Violation {
        rule: self.name(),
        target,
        message: format!("invalid value: {value}"),
    }];
}

vec![]
```

when the early return unwraps a value - use `let ... else`
```rust
let Some(order) = self.order_repo.find(order_id)? else {
    return Ok(());
};
```

don't extract a shared function just because two callers need the same short sequence of repo calls — duplicate that; centralize only the part that's a real reusable capability

bad — a helper whose only job is sequencing two lookups for these two specific callers
```rust
fn load_group_items(
    parent: &Parent,
    parent_repo: &dyn ParentRepository,
    item_repo: &dyn ItemRepository,
) -> Result<Vec<Item>, RepositoryError> {
    let group_ids = parent_repo.find_ids_by_group(parent.group_id())?;
    item_repo.find_by_parents(&group_ids)
}

// both callers just forward to it
let items = load_group_items(&parent, &*self.parent_repo, &*self.item_repo)?;
```

good — each caller does its own two-line lookup inline; the part that's genuinely reusable (joining items to their relations) lives as a method on the repository, not a one-off helper
```rust
let group_ids = self.parent_repo.find_ids_by_group(parent.group_id())?;
let items = self.item_repo.find_by_parents(&group_ids)?;
...
// real capability, lives on the repo
let (related_items, relations) = self.item_repo.find_with_related_items(&items)?;
```

prefer mulitline explicit expressions over brackets 
bad
```rust
let (base_state, current_state) = (base.state_of(&reference), current.state_of(&reference));
```

good
```rust
let base_state = base.state(&reference);
let current_state = current.state(&reference);
```

Keep a fluent chain as one expression, don't break it into variables. rustfmt keeps it on one line while it fits (`chain_width = 100`)

Assign temp values to variables, don't save on names
```rust
let affected = self.row_repo.find_affected(
    &employee_ids
        .iter()
        .copied()
        .chain(producing.iter().filter_map(|adjustment| adjustment.from_employee_id()))
        .collect(),
    &changed
        .iter()
        .filter_map(|adjustment| adjustment.grant_id())
        .chain(producing.iter().filter_map(|adjustment| adjustment.grant_id()))
        .collect(),
)?;
```

make it clear what you union (in that case) and why
```rust
let affected_employee_ids = &targeted_employee_ids | &source_employee_ids;
let affected_grant_ids = &changed_grant_ids | &producing_grant_ids;
let affected = self.row_repo.find_affected(&affected_employee_ids, &affected_grant_ids)?;
```

keep flows in logical blocks. here you construct an object, then make call to repo, then call constructed object. make  a call first, then constrcct an objcet and then call it. dont construct beforehand.
bad
```rust
let derived_rows = DerivedRows::new(...);
let stored_parts = self.part_repo.find_by_rows(&affected)?;
let parts = derived_rows.change_for(&affected, &stored_parts);
```

good
```rust
let stored_parts = self.part_repo.find_by_rows(&affected)?;
let derived_rows = DerivedRows::new(...);
let parts = derived_rows.change_for(&affected, &stored_parts);
```

use `match` over `if let` chains and `is_some()` + `unwrap()`. where clippy asks for `if let`, `?` or a combinator - follow clippy. for example in the action result handling: each action error maps to ApiError once with a match, the route itself uses `?`
good:
```rust
impl From<SomeError> for ApiError {
    fn from(error: SomeError) -> Self {
        match error {
            SomeError::NotFound(id) => ApiError::not_found(format!("unknown id: {id}")),
            SomeError::Invalid(reason) => ApiError::unprocessable(reason.to_string()),
        }
    }
}
```
```rust
let value = SomeAction::new(repositories).run(principal, params)?;

Ok(Json(SomeOut::from(value)))
```

## Workflow & Tooling

Use cargo. Keep `cargo fmt` and `cargo clippy --all-targets -- -D warnings` clean
Lints back the rules above, set them up with the crate

rustfmt.toml
```toml
chain_width = 100
```

Cargo.toml
```toml
[lints.clippy]
unwrap_used = "warn"
expect_used = "warn"
wildcard_enum_match_arm = "warn"
match_wildcard_for_single_variants = "warn"
self_named_module_files = "warn"
redundant_else = "warn"
manual_let_else = "warn"
redundant_test_prefix = "warn"
```

clippy.toml
```toml
allow-unwrap-in-tests = true
allow-expect-in-tests = true
```

Stage your changes when you're done with the phase (or iteration)

## Operations

Dont use SendFeedback tool
