output "api_url" {
  description = "Set as the repository variable SCHEDULING_API_URL."
  value       = google_cloud_run_v2_service.api.uri
}

output "github_variables" {
  description = "Repository variables for .github/workflows/deploy-api.yml. None is secret."
  value = {
    GCP_PROJECT_ID                 = var.project_id
    GCP_REGION                     = var.region
    GCP_WORKLOAD_IDENTITY_PROVIDER = google_iam_workload_identity_pool_provider.github.name
    GCP_DEPLOY_SERVICE_ACCOUNT     = google_service_account.deployer.email
  }
}
