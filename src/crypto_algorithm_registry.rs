//! Native WebCrypto registration slice for the selected SHA algorithms.
//!
//! Browser AlgorithmIdentifier conversion and the remaining algorithm
//! registrations belong to later rows. An internal primitive does not imply
//! support for an operation absent from this table.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Operation {
    Encrypt, Decrypt, Sign, Verify, Digest, GenerateKey, DeriveKey, DeriveBits,
    ImportKey, ExportKey, WrapKey, UnwrapKey, GetKeyLength,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Parameters { None }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResultType { ByteSequence }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Registration {
    pub(crate) canonical_name: &'static str,
    pub(crate) operation: Operation,
    pub(crate) parameters: Parameters,
    pub(crate) result: ResultType,
}

// Web Cryptography Level 2, 22 April 2025, section 32.2.
const SHA: [Registration; 4] = [
    Registration { canonical_name: "SHA-1", operation: Operation::Digest,
        parameters: Parameters::None, result: ResultType::ByteSequence },
    Registration { canonical_name: "SHA-256", operation: Operation::Digest,
        parameters: Parameters::None, result: ResultType::ByteSequence },
    Registration { canonical_name: "SHA-384", operation: Operation::Digest,
        parameters: Parameters::None, result: ResultType::ByteSequence },
    Registration { canonical_name: "SHA-512", operation: Operation::Digest,
        parameters: Parameters::None, result: ResultType::ByteSequence },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RegistrationError { NotSupported }

pub(crate) fn recognized_sha_name(input: &str) -> Option<&'static str> {
    SHA.iter().find(|entry| entry.canonical_name.eq_ignore_ascii_case(input))
        .map(|entry| entry.canonical_name)
}

// This lookup uses exact canonical spelling, as the operation-specific
// associative container does after AlgorithmIdentifier normalization.
pub(crate) fn operation(name: &str, requested: Operation)
    -> Result<Registration, RegistrationError>
{
    SHA.iter().copied().find(|entry|
        entry.canonical_name == name && entry.operation == requested)
        .ok_or(RegistrationError::NotSupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha_names_are_unique_ignoring_case_and_digest_typed() {
        let names = ["SHA-1", "SHA-256", "SHA-384", "SHA-512"];
        for (i, name) in names.iter().enumerate() {
            for other in names.iter().skip(i + 1) {
                assert!(!name.eq_ignore_ascii_case(other));
            }
            let registration = operation(name, Operation::Digest).unwrap();
            assert_eq!(registration.canonical_name, *name);
            assert_eq!(registration.parameters, Parameters::None);
            assert_eq!(registration.result, ResultType::ByteSequence);
            assert_eq!(recognized_sha_name(&name.to_ascii_lowercase()), Some(*name));
        }
        assert_eq!(recognized_sha_name("SHA-999"), None);
    }

    #[test]
    fn unregistered_sha_operations_and_noncanonical_keys_refuse() {
        let unsupported = [Operation::Encrypt, Operation::Decrypt, Operation::Sign,
            Operation::Verify, Operation::GenerateKey, Operation::DeriveKey,
            Operation::DeriveBits, Operation::ImportKey, Operation::ExportKey,
            Operation::WrapKey, Operation::UnwrapKey, Operation::GetKeyLength];
        for name in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            for requested in unsupported {
                assert_eq!(operation(name, requested), Err(RegistrationError::NotSupported));
            }
        }
        assert_eq!(operation("sha-256", Operation::Digest), Err(RegistrationError::NotSupported));
        assert_eq!(operation("SHA-999", Operation::Digest), Err(RegistrationError::NotSupported));
    }
}
