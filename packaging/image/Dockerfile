# The container image of the `taktsim` program (ADR-0059). ci/image-build.sh
# builds it, for linux/amd64 and linux/arm64, from the release's own Linux
# archives: nothing is compiled here, and there is no RUN, so building the image
# for another architecture needs no emulation.
#
# The base holds glibc, libgcc and the CA certificates, with no shell and no
# package manager; its user is not root. Pinned by digest; Dependabot proposes
# a newer one.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG TARGETARCH
COPY ${TARGETARCH}/taktsim /usr/local/bin/taktsim
COPY ${TARGETARCH}/LICENSE-MIT ${TARGETARCH}/LICENSE-APACHE /usr/share/doc/taktsim/
# Where the user's folder is mounted. Made by root, so that without a mount a run
# is refused instead of stored in the container, where it would be lost.
USER 0
WORKDIR /work
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/taktsim"]
