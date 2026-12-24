# How is the engine released?

The engine has one version, that of all its images, and one release tag, `engine-v<version>`.
release-please keeps a release pull request open; a maintainer merging it is the only step of a
release. The tag it pushes starts the `release` workflow, which publishes the images on GitHub
Container Registry and the GitHub Release. The first version is 0.1.0.

Releases stay off until the repository variable `RELEASES` is `on`: before that, no release pull
request appears, and a tag publishes nothing. [Turning releases on](#turning-releases-on) says how
they start.

## What a release publishes

Eight images, each for arm64 and x86-64, on `ghcr.io/aikuora/`, tagged with the version and signed by
digest with cosign, with no key: the signature's identity is the workflow and its tag. A published
name is permanent, so the images for local use only say it in theirs, with `dev`.

| Image | Where it may run |
|---|---|
| `engine-conductor`, `engine-vault`, `engine-egress`, `engine-sandbox` | Any installation of the engine |
| `engine-dev-model`, `engine-dev-issuer`, `engine-dev-keys`, `engine-dev-standin` | **For local use only**: an engine on one machine. The test model accepts any key and the test issuer signs anyone in with no password, so they are never deployed anywhere else. Each has the label `com.aikuora.engine.local-use-only=true`, and the Release's text says it |

The GitHub Release holds these files:

| File | What it is |
|---|---|
| `images.json` | Each image with its digest, below |
| `compose.yaml` | [`deploy/dev/compose.yaml`](../deploy/dev/compose.yaml), which runs the engine on one machine from the images |
| The rest | Every contract of `contracts/external/`, under its own name |

`images.json` is for scripts. It calls each image as the Compose file does, `conductor` or `model`,
and `image` is its published name. `digest` is that of the index that joins both processors, the one to
pull and to verify:

```json
{
  "version": "0.1.0",
  "images": {
    "conductor": {
      "image": "ghcr.io/aikuora/engine-conductor",
      "digest": "sha256:<64 hexadecimal digits>",
      "platforms": ["linux/amd64", "linux/arm64"],
      "localUseOnly": false
    }
  }
}
```

```sh
gh release download engine-v0.1.0 --repo aikuora/engine --pattern images.json
jq -r '.images[] | "\(.image)@\(.digest)"' images.json
```

## From a merged change to a published version

| Step | Who | What happens |
|---|---|---|
| A pull request merges into `main` | A maintainer, or its auto-merge | The `release-please` job of `main.yml`, acting as a GitHub App, opens or updates the release pull request, `chore: release main`, with the next version and its entry in `CHANGELOG.md`. The App's token makes the pull request's CI run |
| The release pull request merges | A maintainer, by hand: it is never set to merge on its own | release-please, as the same App, tags the commit and creates its GitHub Release as a draft. Nothing is published yet |
| The `release` workflow runs | The tag's push starts it | `candidate` runs every check and test, builds the images on a machine of each architecture and writes the files; only if all of it passes, `publish` pushes and signs the images, attaches the files and publishes the draft |

`candidate` is the workflow `release-candidate.yml`, whose token only reads the repository. It gives
each image its digest before anything is pushed, and `publish`, which builds nothing, checks that the
registry serves that same digest before it signs. `publish` alone may write, in the `release`
environment, which only release tags may use.

If `candidate` fails, nothing is published, the Release stays a draft, and the fix ships as the next
version. If `publish` fails halfway, some images may be pushed already: run its failed job again
within a day, while the run still holds the images it built, and it pushes the same ones. A version
whose Release is published is never published again.

The scripts are in `deploy/release/`: `build.ts` builds, `assemble.ts` joins and writes, `publish.ts`
pushes and signs, and `images.ts` names the images. `moon run release:test` tests them with no
Docker and no network.

### Versions

Below 1.0, `feat` raises the minor version, `fix`, `perf` and `revert` raise the patch, and a
breaking change also raises the minor. The other types raise nothing, and a changelog that would list
nothing makes no release. `release-please-config.json` holds these settings and
`.release-please-manifest.json` the last released version: at `0.0.0`, `initial-version` makes the
first release 0.1.0. The release also writes the version into `crates/link/src/lib.rs`, in the `User-Agent` `egress`
sends. The `Cargo.toml` files keep `0.0.0`, since no crate is published. Each contract
has a version of its own, in its document.

## Rehearsing a release

The `release-rehearsal` workflow runs the same `candidate` on any branch, by hand, and stops there:

```sh
gh workflow run release-rehearsal.yml --repo aikuora/engine --ref main
```

It publishes nothing and could not: its token only reads the repository. It does not wait for
`RELEASES`. Its images have the version `0.0.0-rehearsal`, and stay with the files in the run's
`release` artifact for a day. It does not rehearse `publish`: the push, the signatures and the
Release happen for the first time in a real release.

On one machine, build some images for its own processor. Docker must keep its images in containerd,
or have a builder of its `docker-container` driver in use:

```sh
node deploy/release/build.ts 0.0.0-rehearsal "$(git rev-parse HEAD)" target/release-builds keys
```

## What GitHub holds

| Where | Name | What it is |
|---|---|---|
| The repository's Actions variables | `RELEASES` | `on` runs `release-please` and the `release` workflow; unset, or any other value, skips every job of both |
| The repository's Actions variables | `RELEASE_APP_CLIENT_ID` | The client ID of the GitHub App release-please acts as, with Contents, Pull requests and Issues read and write |
| The repository's Actions secrets | `RELEASE_APP_PRIVATE_KEY` | That App's private key, replaced every year |
| The repository's environments | `release` | Deployments allowed only from tags matching `engine-v*`; no secrets |
| The repository's rulesets | Release tags | Only that App may create, move or delete a tag matching `engine-v*` |
| The organization's packages | `engine-<name>`, `engine-dev-<name>` | One per image. A package that a workflow first pushes with its own token takes the visibility of the workflow's repository, so each is public from its first push, which cannot be undone |

## Turning releases on

A maintainer does this once, in this order:

1. **Rehearse,** as above, and go on only once it passes.
2. **Give release-please its App:** add this repository to the App's repositories, and set the
   variable `RELEASE_APP_CLIENT_ID` and the secret `RELEASE_APP_PRIVATE_KEY`.
3. **Protect the tags:** make the `release` environment and the release tags' ruleset ([What GitHub
   holds](#what-github-holds)), before `RELEASES` is on: GitHub makes an environment that does not
   exist, open to every branch, the first time a job names it.
4. **Set `RELEASES` to `on`.** The next push to `main` opens the release pull request with 0.1.0;
   running the last run of `main` again does too.
5. **Merge the release pull request,** which starts the release and makes its images public.
6. **Check that anyone can pull the images,** once the `release` workflow passes: verify one, as
   below, on a machine that is not signed in to `ghcr.io`.

## Verifying an image

With cosign 3, and the digest `images.json` gives:

```sh
cosign verify ghcr.io/aikuora/engine-conductor@<digest> \
  --certificate-identity https://github.com/aikuora/engine/.github/workflows/release.yml@refs/tags/engine-v0.1.0 \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```
