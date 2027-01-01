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

/// The whole reference must name the subject: the bare id, `Patient/<id>`, or an
/// absolute URL that ends in it. Comparing only the last segment would take
/// `Patient/42/_history/1` for patient `1`.
fn reference_matches_subject(reference: &str, subject: &str) -> bool {
    let Some(before) = reference.strip_suffix(subject) else {
        return false;
    };
    match before.strip_suffix("Patient/") {
        Some("") => true,
        Some(base) => {
            base.ends_with('/') && (base.starts_with("https://") || base.starts_with("http://"))
        }
        None => before.is_empty(),
    }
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
    fn the_usual_ways_to_name_a_patient() {
        for reference in ["42", "Patient/42", "https://ehr.test/fhir/Patient/42"] {
            let r = json!({"resourceType": "Observation", "subject": {"reference": reference}});
            assert!(
                fhir_resource_belongs_to_subject("Observation", "x", &r, "42"),
                "{reference}"
            );
        }
    }

    #[test]
    fn the_end_of_another_reference_is_not_the_subject() {
        for reference in [
            "Patient/42/_history/1",
            "https://ehr.test/fhir/Patient/42/_history/1",
            "Patient/site-b/1",
            "Group/1",
            "Observation/1",
        ] {
            let r = json!({"resourceType": "Observation", "subject": {"reference": reference}});
            assert!(
                !fhir_resource_belongs_to_subject("Observation", "x", &r, "1"),
                "{reference}"
            );
        }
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
