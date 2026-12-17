//! Object-level authorization: consented subject must own the resource.

use serde_json::Value;

/// Whether a stored FHIR resource belongs to `subject` (fail-closed).
pub fn fhir_resource_belongs_to_subject(
    resource_type: &str,
    id: &str,
    resource: &Value,
    subject: &str,
) -> bool {
    if subject.is_empty() {
        return false;
    }
    if resource_type == "Patient" {
        return id == subject || resource.get("id").and_then(|v| v.as_str()) == Some(subject);
    }
    // A resource that names two patients belongs to neither.
    let mut references = ["/subject", "/patient"]
        .iter()
        .filter_map(|pointer| resource.pointer(pointer))
        .map(|holder| holder.get("reference").and_then(Value::as_str))
        .peekable();
    references.peek().is_some()
        && references.all(|reference| {
            reference.is_some_and(|reference| reference_matches_subject(reference, subject))
        })
}

fn reference_matches_subject(reference: &str, subject: &str) -> bool {
    if reference == subject {
        return true;
    }
    let tail = reference.rsplit('/').next().unwrap_or(reference);
    tail == subject || reference == format!("Patient/{subject}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn patient_id_must_match() {
        let r = json!({"resourceType": "Patient", "id": "patient/42"});
        assert!(fhir_resource_belongs_to_subject(
            "Patient",
            "patient/42",
            &r,
            "patient/42"
        ));
        assert!(!fhir_resource_belongs_to_subject(
            "Patient",
            "patient/42",
            &r,
            "patient/99"
        ));
    }

    #[test]
    fn observation_subject_reference() {
        let r = json!({
            "resourceType": "Observation",
            "id": "obs-1",
            "subject": {"reference": "Patient/patient/42"}
        });
        assert!(fhir_resource_belongs_to_subject(
            "Observation",
            "obs-1",
            &r,
            "patient/42"
        ));
        assert!(!fhir_resource_belongs_to_subject(
            "Observation",
            "obs-1",
            &r,
            "patient/99"
        ));
    }

    #[test]
    fn two_different_patients_are_denied() {
        let r = json!({
            "resourceType": "AllergyIntolerance",
            "subject": {"reference": "Patient/a"},
            "patient": {"reference": "Patient/b"}
        });
        for subject in ["a", "b"] {
            assert!(!fhir_resource_belongs_to_subject(
                "AllergyIntolerance",
                "x",
                &r,
                subject
            ));
        }
    }

    #[test]
    fn observation_without_subject_denied() {
        let r = json!({"resourceType": "Observation", "id": "obs-1"});
        assert!(!fhir_resource_belongs_to_subject(
            "Observation",
            "obs-1",
            &r,
            "patient/42"
        ));
    }
}
