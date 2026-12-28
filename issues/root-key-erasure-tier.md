# Deletion for good rests on overwriting a file in place
> Summary: spec/crypto.md, Deleted stays deleted, needs erasable key storage where the platform has it. The only root storage built, `FileRoot`, overwrites a file, which SSD remapping, copy-on-write file systems and cloud disks keep recoverable below the file system.
> Priority: normal
> Tags: security, store

To build behind `RootStorage`, each a platform dependency behind a feature: TPM 2.0 NV index (Linux, Windows), Secure Enclave keychain item (Apple), Android Keystore or StrongBox. Browsers are out of scope (Tess). Nothing reports which root storage a node uses: a `store` notification could come with the tiers.
