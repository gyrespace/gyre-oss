import { defineConfig } from '@hey-api/openapi-ts';

// Generates the typed API client from the OpenAPI document that
// `api_service_openapi` prints. Run it through `just gen-api`.
export default defineConfig({
  input: './src/lib/service-clients/api-service/openapi.json',
  output: './src/lib/service-clients/api-service/generated',
});
