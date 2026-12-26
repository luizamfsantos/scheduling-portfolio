data "google_project" "this" {
  # Read after the APIs are enabled, so the first plan works on a new project.
  depends_on = [google_project_service.required]
}

# A budget only sends email, to the billing account's admins. It does not stop
# spending; max_instance_count is what bounds the cost.
resource "google_billing_budget" "monthly" {
  provider = google.billing

  billing_account = var.billing_account
  display_name    = "${var.project_id} monthly"

  budget_filter {
    projects = ["projects/${data.google_project.this.number}"]
    # Count list cost after free tiers, but before promotional credits, which
    # would otherwise hide the spend until they run out.
    credit_types_treatment = "INCLUDE_SPECIFIED_CREDITS"
    credit_types           = ["FREE_TIER"]
  }

  amount {
    specified_amount {
      units = tostring(var.budget_amount)
    }
  }

  dynamic "threshold_rules" {
    for_each = [0.5, 0.9, 1.0]
    content {
      threshold_percent = threshold_rules.value
    }
  }

  threshold_rules {
    threshold_percent = 1.0
    spend_basis       = "FORECASTED_SPEND"
  }

  depends_on = [google_project_service.required]
}
