CREATE TYPE public.attempt_reason_enum AS ENUM (
    'original',
    'intentional_rerun',
    'retry',
    'recovery'
);
CREATE TYPE public.claim_family_enum AS ENUM (
    'official_event',
    'macro_policy',
    'legal_case',
    'narrative_manual',
    'generic_manual'
);
CREATE TYPE public.claim_type_enum AS ENUM (
    'fact',
    'forecast',
    'opinion',
    'rule_note',
    'social_signal'
);
CREATE TYPE public.confidence_label_enum AS ENUM (
    'high',
    'medium',
    'low'
);
CREATE TYPE public.consensus_label_enum AS ENUM (
    'bullish',
    'bearish',
    'mixed',
    'unclear'
);
CREATE TYPE public.consensus_strength_enum AS ENUM (
    'weak',
    'medium',
    'strong'
);
CREATE TYPE public.directness_enum AS ENUM (
    'direct',
    'indirect',
    'background'
);
CREATE TYPE public.evidence_role_enum AS ENUM (
    'outcome',
    'direct_support',
    'direct_contradiction',
    'procedural',
    'background',
    'commentary',
    'timing',
    'sentiment'
);
CREATE TYPE public.execution_result_mode_enum AS ENUM (
    'model',
    'deterministic_fallback',
    'skipped',
    'failed'
);
CREATE TYPE public.input_type_enum AS ENUM (
    'market_url',
    'market_id',
    'custom_claim'
);
CREATE TYPE public.journal_event_type_enum AS ENUM (
    'before',
    'after'
);
CREATE TYPE public.mode_enum AS ENUM (
    'auto',
    'manual'
);
CREATE TYPE public.narrative_phase_enum AS ENUM (
    'fresh',
    'emerging',
    'crowded',
    'priced_in'
);
CREATE TYPE public.priced_in_risk_label_enum AS ENUM (
    'low',
    'medium',
    'high'
);
CREATE TYPE public.published_forecast_attempt_reason_enum AS ENUM (
    'original',
    'intentional_rerun',
    'retry',
    'recovery'
);
CREATE TYPE public.published_forecast_quality_enum AS ENUM (
    'unknown',
    'clean',
    'warning',
    'invalid'
);
CREATE TYPE public.qualitative_label_enum AS ENUM (
    'leans_yes',
    'leans_no',
    'mixed',
    'insufficient_basis'
);
CREATE TYPE public.recommendation_label_enum AS ENUM (
    'lean_yes',
    'lean_no',
    'no_edge',
    'needs_more_research',
    'analysis_only'
);
CREATE TYPE public.request_status_enum AS ENUM (
    'queued',
    'running',
    'complete',
    'failed'
);
CREATE TYPE public.review_decision_enum AS ENUM (
    'approve',
    'reject',
    'watch',
    'rerun'
);
CREATE TYPE public.run_quality_enum AS ENUM (
    'unknown',
    'clean',
    'warning',
    'invalid'
);
CREATE TYPE public.snapshot_type_enum AS ENUM (
    't0',
    '1h',
    '24h',
    '72h',
    'resolved'
);
CREATE TYPE public.source_kind_enum AS ENUM (
    'official',
    'news',
    'premium_news',
    'manual_social',
    'manual_input',
    'live_social'
);
CREATE TYPE public.source_tier_enum AS ENUM (
    'official_primary',
    'official_statement',
    'premium_news',
    'reputable_news',
    'official_social',
    'reporter_social',
    'generic_social',
    'high_trust_social',
    'expert_analysis'
);
CREATE TYPE public.stance_enum AS ENUM (
    'yes',
    'no',
    'neutral'
);
CREATE TYPE public.strength_enum AS ENUM (
    'strong',
    'medium',
    'weak'
);
CREATE TYPE public.template_key_enum AS ENUM (
    'official_event',
    'macro_policy',
    'generic_manual',
    'legal_case',
    'narrative_manual'
);
CREATE TYPE public.verifier_status_enum AS ENUM (
    'supported',
    'ambiguous',
    'rejected'
);
CREATE TABLE public.alembic_version (
    version_num character varying(32) NOT NULL
);
CREATE TABLE public.analysis_requests (
    id integer NOT NULL,
    mode public.mode_enum NOT NULL,
    input_type public.input_type_enum NOT NULL,
    input_text text NOT NULL,
    input_payload json NOT NULL,
    market_id integer,
    template_requested public.template_key_enum,
    template_selected public.template_key_enum,
    status public.request_status_enum NOT NULL,
    current_stage character varying(64),
    error_message text,
    started_at timestamp with time zone,
    completed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    progress_json json NOT NULL
);
CREATE SEQUENCE public.analysis_requests_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.analysis_requests_id_seq OWNED BY public.analysis_requests.id;
CREATE TABLE public.analysis_runs (
    id integer NOT NULL,
    request_id integer NOT NULL,
    market_id integer,
    rule_parse_id integer NOT NULL,
    template_selected public.template_key_enum NOT NULL,
    market_mid_prob double precision,
    yes_exec_price double precision,
    no_exec_price double precision,
    priced_in_risk_label public.priced_in_risk_label_enum,
    p_hat double precision,
    p_low double precision,
    p_high double precision,
    confidence_label public.confidence_label_enum NOT NULL,
    recommendation_label public.recommendation_label_enum NOT NULL,
    why_wrong_summary text,
    final_summary text,
    created_at timestamp with time zone NOT NULL,
    numeric_estimate_available boolean NOT NULL,
    numeric_estimate_reason text,
    qualitative_label public.qualitative_label_enum,
    quality_state public.run_quality_enum DEFAULT 'unknown'::public.run_quality_enum NOT NULL,
    quality_reasons json DEFAULT '[]'::json NOT NULL,
    attempt_reason public.attempt_reason_enum DEFAULT 'original'::public.attempt_reason_enum NOT NULL,
    market_match_json json DEFAULT '{}'::json NOT NULL,
    evidence_update double precision,
    blind_p_hat double precision
);
CREATE SEQUENCE public.analysis_runs_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.analysis_runs_id_seq OWNED BY public.analysis_runs.id;
CREATE TABLE public.documents (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    source_id integer NOT NULL,
    canonical_url character varying(1000),
    title character varying(500),
    domain character varying(255),
    extractor character varying(64),
    content_text text NOT NULL,
    content_hash character varying(255) NOT NULL,
    word_count integer NOT NULL,
    fetched_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.documents_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.documents_id_seq OWNED BY public.documents.id;
CREATE TABLE public.execution_events (
    id integer NOT NULL,
    request_id integer NOT NULL,
    analysis_run_id integer,
    stage_key character varying(64) NOT NULL,
    event_kind character varying(32) NOT NULL,
    provider character varying(64),
    model character varying(255),
    task_name character varying(128),
    prompt_version character varying(128),
    result_mode public.execution_result_mode_enum NOT NULL,
    cache_hit boolean DEFAULT false NOT NULL,
    attempt_count integer DEFAULT 1 NOT NULL,
    latency_ms integer DEFAULT 0 NOT NULL,
    prompt_tokens integer DEFAULT 0 NOT NULL,
    completion_tokens integer DEFAULT 0 NOT NULL,
    estimated_cost_usd double precision DEFAULT '0'::double precision NOT NULL,
    error_class character varying(255),
    detail_json json DEFAULT '{}'::json NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.execution_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.execution_events_id_seq OWNED BY public.execution_events.id;
CREATE TABLE public.fact_claims (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    source_id integer NOT NULL,
    normalized_fact text NOT NULL,
    exact_quote text NOT NULL,
    claim_type public.claim_type_enum NOT NULL,
    directness public.directness_enum NOT NULL,
    event_date timestamp with time zone,
    extracted_timestamp timestamp with time zone,
    verifier_status public.verifier_status_enum NOT NULL,
    verifier_notes text,
    uniqueness_group character varying(255),
    created_at timestamp with time zone NOT NULL,
    evidence_role public.evidence_role_enum NOT NULL,
    passage_id integer
);
CREATE SEQUENCE public.fact_claims_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.fact_claims_id_seq OWNED BY public.fact_claims.id;
CREATE TABLE public.factors (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    fact_claim_id integer NOT NULL,
    stance public.stance_enum NOT NULL,
    strength public.strength_enum NOT NULL,
    source_weight double precision NOT NULL,
    freshness_multiplier double precision NOT NULL,
    uniqueness_multiplier double precision NOT NULL,
    template_multiplier double precision NOT NULL,
    final_weight double precision NOT NULL,
    rationale text,
    created_at timestamp with time zone NOT NULL,
    evidence_role public.evidence_role_enum NOT NULL,
    used_in_scoring boolean NOT NULL,
    exclusion_reason text
);
CREATE SEQUENCE public.factors_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.factors_id_seq OWNED BY public.factors.id;
CREATE TABLE public.journal_events (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    event_type public.journal_event_type_enum NOT NULL,
    payload_json json DEFAULT '{}'::json NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.journal_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.journal_events_id_seq OWNED BY public.journal_events.id;
CREATE TABLE public.market_price_points (
    id integer NOT NULL,
    market_id integer NOT NULL,
    token_id character varying(255) NOT NULL,
    outcome character varying(8) NOT NULL,
    price double precision NOT NULL,
    observed_at timestamp with time zone NOT NULL,
    fetched_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.market_price_points_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.market_price_points_id_seq OWNED BY public.market_price_points.id;
CREATE TABLE public.markets (
    id integer NOT NULL,
    polymarket_id character varying(255) NOT NULL,
    title character varying(500) NOT NULL,
    url character varying(1000),
    rules_text text,
    description text,
    yes_bid double precision,
    yes_ask double precision,
    no_bid double precision,
    no_ask double precision,
    liquidity double precision,
    volume_24h double precision,
    spread double precision,
    expiry_at timestamp with time zone,
    status character varying(64),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    resolved_outcome character varying(16),
    resolved_at timestamp with time zone,
    yes_token_id character varying(255),
    no_token_id character varying(255)
);
CREATE SEQUENCE public.markets_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.markets_id_seq OWNED BY public.markets.id;
CREATE TABLE public.model_response_caches (
    id integer NOT NULL,
    provider character varying(64) NOT NULL,
    model character varying(128) NOT NULL,
    task_name character varying(128) NOT NULL,
    prompt_version character varying(64) NOT NULL,
    input_hash character varying(64) NOT NULL,
    output_json json NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);
CREATE SEQUENCE public.model_response_caches_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.model_response_caches_id_seq OWNED BY public.model_response_caches.id;
CREATE TABLE public.passages (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    source_id integer NOT NULL,
    document_id integer NOT NULL,
    passage_index integer NOT NULL,
    relevance_score double precision NOT NULL,
    text text NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.passages_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.passages_id_seq OWNED BY public.passages.id;
CREATE TABLE public.published_forecasts (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    request_id integer NOT NULL,
    market_id integer,
    published_at timestamp with time zone NOT NULL,
    model_version character varying(255) NOT NULL,
    prompt_versions_json json DEFAULT '{}'::json NOT NULL,
    market_snapshot_json json DEFAULT '{}'::json NOT NULL,
    quality_state public.published_forecast_quality_enum NOT NULL,
    attempt_reason public.published_forecast_attempt_reason_enum NOT NULL,
    is_repeat boolean DEFAULT false NOT NULL,
    p_hat double precision,
    market_mid_prob double precision,
    blind_p_hat double precision
);
CREATE SEQUENCE public.published_forecasts_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.published_forecasts_id_seq OWNED BY public.published_forecasts.id;
CREATE TABLE public.recommendations (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    recommendation_label public.recommendation_label_enum NOT NULL,
    confidence_label public.confidence_label_enum NOT NULL,
    edge_yes double precision,
    edge_no double precision,
    rationale_json json NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.recommendations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.recommendations_id_seq OWNED BY public.recommendations.id;
CREATE TABLE public.reviews (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    decision public.review_decision_enum NOT NULL,
    note text,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.reviews_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.reviews_id_seq OWNED BY public.reviews.id;
CREATE TABLE public.rule_parses (
    id integer NOT NULL,
    analysis_request_id integer NOT NULL,
    market_id integer,
    question_text text NOT NULL,
    event text NOT NULL,
    entity_names json NOT NULL,
    action text NOT NULL,
    deadline_text character varying(255),
    deadline_utc timestamp with time zone,
    timezone_text character varying(128),
    resolution_definition text,
    official_resolution_source character varying(1000),
    fallback_sources json NOT NULL,
    official_domains json NOT NULL,
    ambiguity_flags json NOT NULL,
    clarity_score double precision NOT NULL,
    resolution_risk double precision NOT NULL,
    suitable_for_auto boolean NOT NULL,
    template_detected public.template_key_enum NOT NULL,
    created_at timestamp with time zone NOT NULL,
    claim_family public.claim_family_enum NOT NULL,
    yes_condition text NOT NULL,
    no_condition text NOT NULL,
    directional_scoring_policy json NOT NULL,
    deadline_provenance json DEFAULT '{}'::json NOT NULL
);
CREATE SEQUENCE public.rule_parses_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.rule_parses_id_seq OWNED BY public.rule_parses.id;
CREATE TABLE public.snapshots (
    id integer NOT NULL,
    market_id integer NOT NULL,
    analysis_run_id integer,
    snapshot_type public.snapshot_type_enum NOT NULL,
    yes_bid double precision,
    yes_ask double precision,
    no_bid double precision,
    no_ask double precision,
    midpoint_yes double precision,
    outcome character varying(64),
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.snapshots_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.snapshots_id_seq OWNED BY public.snapshots.id;
CREATE TABLE public.social_intel_summaries (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    consensus_label public.consensus_label_enum NOT NULL,
    consensus_strength public.consensus_strength_enum NOT NULL,
    narrative_phase public.narrative_phase_enum NOT NULL,
    summary text NOT NULL,
    key_themes json NOT NULL,
    trusted_accounts_count integer NOT NULL,
    broad_posts_sampled integer NOT NULL,
    created_at timestamp with time zone NOT NULL
);
CREATE SEQUENCE public.social_intel_summaries_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.social_intel_summaries_id_seq OWNED BY public.social_intel_summaries.id;
CREATE TABLE public.sources (
    id integer NOT NULL,
    analysis_run_id integer NOT NULL,
    url character varying(1000),
    domain character varying(255),
    title character varying(500),
    source_kind public.source_kind_enum NOT NULL,
    source_tier public.source_tier_enum NOT NULL,
    published_at timestamp with time zone,
    fetched_at timestamp with time zone NOT NULL,
    content_hash character varying(255) NOT NULL,
    excerpt text NOT NULL,
    canonical_url character varying(1000),
    is_paywalled boolean NOT NULL,
    metadata_json json NOT NULL,
    created_at timestamp with time zone NOT NULL,
    lane character varying(64) DEFAULT 'unknown'::character varying NOT NULL,
    exclusion_reason text
);
CREATE SEQUENCE public.sources_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.sources_id_seq OWNED BY public.sources.id;
ALTER TABLE ONLY public.analysis_requests ALTER COLUMN id SET DEFAULT nextval('public.analysis_requests_id_seq'::regclass);
ALTER TABLE ONLY public.analysis_runs ALTER COLUMN id SET DEFAULT nextval('public.analysis_runs_id_seq'::regclass);
ALTER TABLE ONLY public.documents ALTER COLUMN id SET DEFAULT nextval('public.documents_id_seq'::regclass);
ALTER TABLE ONLY public.execution_events ALTER COLUMN id SET DEFAULT nextval('public.execution_events_id_seq'::regclass);
ALTER TABLE ONLY public.fact_claims ALTER COLUMN id SET DEFAULT nextval('public.fact_claims_id_seq'::regclass);
ALTER TABLE ONLY public.factors ALTER COLUMN id SET DEFAULT nextval('public.factors_id_seq'::regclass);
ALTER TABLE ONLY public.journal_events ALTER COLUMN id SET DEFAULT nextval('public.journal_events_id_seq'::regclass);
ALTER TABLE ONLY public.market_price_points ALTER COLUMN id SET DEFAULT nextval('public.market_price_points_id_seq'::regclass);
ALTER TABLE ONLY public.markets ALTER COLUMN id SET DEFAULT nextval('public.markets_id_seq'::regclass);
ALTER TABLE ONLY public.model_response_caches ALTER COLUMN id SET DEFAULT nextval('public.model_response_caches_id_seq'::regclass);
ALTER TABLE ONLY public.passages ALTER COLUMN id SET DEFAULT nextval('public.passages_id_seq'::regclass);
ALTER TABLE ONLY public.published_forecasts ALTER COLUMN id SET DEFAULT nextval('public.published_forecasts_id_seq'::regclass);
ALTER TABLE ONLY public.recommendations ALTER COLUMN id SET DEFAULT nextval('public.recommendations_id_seq'::regclass);
ALTER TABLE ONLY public.reviews ALTER COLUMN id SET DEFAULT nextval('public.reviews_id_seq'::regclass);
ALTER TABLE ONLY public.rule_parses ALTER COLUMN id SET DEFAULT nextval('public.rule_parses_id_seq'::regclass);
ALTER TABLE ONLY public.snapshots ALTER COLUMN id SET DEFAULT nextval('public.snapshots_id_seq'::regclass);
ALTER TABLE ONLY public.social_intel_summaries ALTER COLUMN id SET DEFAULT nextval('public.social_intel_summaries_id_seq'::regclass);
ALTER TABLE ONLY public.sources ALTER COLUMN id SET DEFAULT nextval('public.sources_id_seq'::regclass);
ALTER TABLE ONLY public.alembic_version
    ADD CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num);
ALTER TABLE ONLY public.analysis_requests
    ADD CONSTRAINT pk_analysis_requests PRIMARY KEY (id);
ALTER TABLE ONLY public.analysis_runs
    ADD CONSTRAINT pk_analysis_runs PRIMARY KEY (id);
ALTER TABLE ONLY public.documents
    ADD CONSTRAINT pk_documents PRIMARY KEY (id);
ALTER TABLE ONLY public.execution_events
    ADD CONSTRAINT pk_execution_events PRIMARY KEY (id);
ALTER TABLE ONLY public.fact_claims
    ADD CONSTRAINT pk_fact_claims PRIMARY KEY (id);
ALTER TABLE ONLY public.factors
    ADD CONSTRAINT pk_factors PRIMARY KEY (id);
ALTER TABLE ONLY public.journal_events
    ADD CONSTRAINT pk_journal_events PRIMARY KEY (id);
ALTER TABLE ONLY public.market_price_points
    ADD CONSTRAINT pk_market_price_points PRIMARY KEY (id);
ALTER TABLE ONLY public.markets
    ADD CONSTRAINT pk_markets PRIMARY KEY (id);
ALTER TABLE ONLY public.model_response_caches
    ADD CONSTRAINT pk_model_response_caches PRIMARY KEY (id);
ALTER TABLE ONLY public.passages
    ADD CONSTRAINT pk_passages PRIMARY KEY (id);
ALTER TABLE ONLY public.published_forecasts
    ADD CONSTRAINT pk_published_forecasts PRIMARY KEY (id);
ALTER TABLE ONLY public.recommendations
    ADD CONSTRAINT pk_recommendations PRIMARY KEY (id);
ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT pk_reviews PRIMARY KEY (id);
ALTER TABLE ONLY public.rule_parses
    ADD CONSTRAINT pk_rule_parses PRIMARY KEY (id);
ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT pk_snapshots PRIMARY KEY (id);
ALTER TABLE ONLY public.social_intel_summaries
    ADD CONSTRAINT pk_social_intel_summaries PRIMARY KEY (id);
ALTER TABLE ONLY public.sources
    ADD CONSTRAINT pk_sources PRIMARY KEY (id);
ALTER TABLE ONLY public.journal_events
    ADD CONSTRAINT uq_journal_event_time UNIQUE (analysis_run_id, event_type, created_at);
ALTER TABLE ONLY public.market_price_points
    ADD CONSTRAINT uq_market_price_points_market_id UNIQUE (market_id, token_id, observed_at);
ALTER TABLE ONLY public.model_response_caches
    ADD CONSTRAINT uq_model_response_cache_lookup UNIQUE (provider, model, task_name, prompt_version, input_hash);
ALTER TABLE ONLY public.published_forecasts
    ADD CONSTRAINT uq_published_forecasts_analysis_run_id UNIQUE (analysis_run_id);
CREATE INDEX ix_analysis_runs_request_id ON public.analysis_runs USING btree (request_id);
CREATE INDEX ix_documents_analysis_run_id ON public.documents USING btree (analysis_run_id);
CREATE INDEX ix_documents_source_id ON public.documents USING btree (source_id);
CREATE INDEX ix_execution_events_analysis_run_id ON public.execution_events USING btree (analysis_run_id);
CREATE INDEX ix_execution_events_request_id ON public.execution_events USING btree (request_id);
CREATE INDEX ix_execution_events_stage_key ON public.execution_events USING btree (stage_key);
CREATE INDEX ix_fact_claims_analysis_run_id ON public.fact_claims USING btree (analysis_run_id);
CREATE INDEX ix_factors_analysis_run_id ON public.factors USING btree (analysis_run_id);
CREATE INDEX ix_journal_events_analysis_run_id ON public.journal_events USING btree (analysis_run_id);
CREATE INDEX ix_market_price_points_market_id ON public.market_price_points USING btree (market_id);
CREATE UNIQUE INDEX ix_markets_polymarket_id ON public.markets USING btree (polymarket_id);
CREATE INDEX ix_passages_analysis_run_id ON public.passages USING btree (analysis_run_id);
CREATE INDEX ix_passages_document_id ON public.passages USING btree (document_id);
CREATE INDEX ix_passages_source_id ON public.passages USING btree (source_id);
CREATE UNIQUE INDEX ix_published_forecasts_analysis_run_id ON public.published_forecasts USING btree (analysis_run_id);
CREATE INDEX ix_published_forecasts_market_id ON public.published_forecasts USING btree (market_id);
CREATE INDEX ix_published_forecasts_request_id ON public.published_forecasts USING btree (request_id);
CREATE UNIQUE INDEX ix_recommendations_analysis_run_id ON public.recommendations USING btree (analysis_run_id);
CREATE INDEX ix_reviews_analysis_run_id ON public.reviews USING btree (analysis_run_id);
CREATE INDEX ix_rule_parses_analysis_request_id ON public.rule_parses USING btree (analysis_request_id);
CREATE INDEX ix_snapshots_market_id ON public.snapshots USING btree (market_id);
CREATE UNIQUE INDEX ix_social_intel_summaries_analysis_run_id ON public.social_intel_summaries USING btree (analysis_run_id);
CREATE INDEX ix_sources_analysis_run_id ON public.sources USING btree (analysis_run_id);
ALTER TABLE ONLY public.analysis_requests
    ADD CONSTRAINT fk_analysis_requests_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.analysis_runs
    ADD CONSTRAINT fk_analysis_runs_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.analysis_runs
    ADD CONSTRAINT fk_analysis_runs_request_id_analysis_requests FOREIGN KEY (request_id) REFERENCES public.analysis_requests(id);
ALTER TABLE ONLY public.analysis_runs
    ADD CONSTRAINT fk_analysis_runs_rule_parse_id_rule_parses FOREIGN KEY (rule_parse_id) REFERENCES public.rule_parses(id);
ALTER TABLE ONLY public.documents
    ADD CONSTRAINT fk_documents_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.documents
    ADD CONSTRAINT fk_documents_source_id_sources FOREIGN KEY (source_id) REFERENCES public.sources(id);
ALTER TABLE ONLY public.execution_events
    ADD CONSTRAINT fk_execution_events_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.execution_events
    ADD CONSTRAINT fk_execution_events_request_id_analysis_requests FOREIGN KEY (request_id) REFERENCES public.analysis_requests(id);
ALTER TABLE ONLY public.fact_claims
    ADD CONSTRAINT fk_fact_claims_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.fact_claims
    ADD CONSTRAINT fk_fact_claims_passage_id_passages FOREIGN KEY (passage_id) REFERENCES public.passages(id);
ALTER TABLE ONLY public.fact_claims
    ADD CONSTRAINT fk_fact_claims_source_id_sources FOREIGN KEY (source_id) REFERENCES public.sources(id);
ALTER TABLE ONLY public.factors
    ADD CONSTRAINT fk_factors_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.factors
    ADD CONSTRAINT fk_factors_fact_claim_id_fact_claims FOREIGN KEY (fact_claim_id) REFERENCES public.fact_claims(id);
ALTER TABLE ONLY public.journal_events
    ADD CONSTRAINT fk_journal_events_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.market_price_points
    ADD CONSTRAINT fk_market_price_points_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.passages
    ADD CONSTRAINT fk_passages_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.passages
    ADD CONSTRAINT fk_passages_document_id_documents FOREIGN KEY (document_id) REFERENCES public.documents(id);
ALTER TABLE ONLY public.passages
    ADD CONSTRAINT fk_passages_source_id_sources FOREIGN KEY (source_id) REFERENCES public.sources(id);
ALTER TABLE ONLY public.published_forecasts
    ADD CONSTRAINT fk_published_forecasts_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.published_forecasts
    ADD CONSTRAINT fk_published_forecasts_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.published_forecasts
    ADD CONSTRAINT fk_published_forecasts_request_id_analysis_requests FOREIGN KEY (request_id) REFERENCES public.analysis_requests(id);
ALTER TABLE ONLY public.recommendations
    ADD CONSTRAINT fk_recommendations_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.reviews
    ADD CONSTRAINT fk_reviews_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.rule_parses
    ADD CONSTRAINT fk_rule_parses_analysis_request_id_analysis_requests FOREIGN KEY (analysis_request_id) REFERENCES public.analysis_requests(id);
ALTER TABLE ONLY public.rule_parses
    ADD CONSTRAINT fk_rule_parses_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT fk_snapshots_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT fk_snapshots_market_id_markets FOREIGN KEY (market_id) REFERENCES public.markets(id);
ALTER TABLE ONLY public.social_intel_summaries
    ADD CONSTRAINT fk_social_intel_summaries_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
ALTER TABLE ONLY public.sources
    ADD CONSTRAINT fk_sources_analysis_run_id_analysis_runs FOREIGN KEY (analysis_run_id) REFERENCES public.analysis_runs(id);
INSERT INTO public.alembic_version (version_num) VALUES ('a7b8c9d0e1f2');
